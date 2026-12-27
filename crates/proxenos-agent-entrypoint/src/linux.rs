// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Proxenos agent entrypoint: PID 1 of every native sandbox.
//!
//! Two run modes:
//!
//! 1. `proxenos-agent-entrypoint --daemon` — connect to the daemon
//!    and serve `exec_in` requests over the control channel.
//! 2. `proxenos-agent-entrypoint <cmd> [args...]` — `exec`s the
//!    requested command, replacing the entrypoint's process image.
//!    Used by the OCI spec's one-shot path that the native-Linux
//!    backend wires up in 4.4.
//!
//! Plus the pre-prelude helper modes, dispatched before any PID-1 setup
//! because they run as ordinary children inside an already-set-up
//! sandbox: the two data-plane self-tests (`--egress-selftest`,
//! `--inference-selftest`, v1.0/phase-12) and
//! `--egress-connect <host> <port>` (gortyn/3.2, ADR 0037) — the
//! `ProxyCommand` the injected ssh_config stanza names, a stdio↔CONNECT
//! pump to the in-guest egress relay. Its exit contract is
//! `proxenos-ssh`'s: `255` plus ONE `proxenos-agent-entrypoint:` stderr
//! line for any failure before the tunnel exists (the other modes use
//! 64 / 2 / 1 / 127 as documented at each site).
//!
//! Two identity sources — the container path and the kernel-cmdline
//! VM path (shared by both VM backends):
//!
//! - **Linux container path** (4.4): identity from env
//!   (`PROXENOS_SANDBOX_ID` + `PROXENOS_SANDBOX_NONCE`), daemon
//!   socket is a bind-mounted Unix socket at
//!   `/run/proxenos/daemon.sock`. The native-Linux backend's
//!   libcontainer spec passes these env vars and the bind mount.
//! - **VM path** — identity from `/proc/cmdline` tokens
//!   (`proxenos.sandbox_id=` + `proxenos.nonce=`), daemon socket is
//!   `AF_VSOCK` CID=2 port=52000. Two backends share it, dispatched
//!   by `proxenos.transport` in `/proc/cmdline`: **macOS AVF**
//!   (`=vsock`, 4.5d) over virtio-vsock, and **Windows HCS**
//!   (`=hvsock`, v1.0/phase-12) over Hyper-V `hv_sock` — which
//!   presents the same `AF_VSOCK` ABI, so the dial and handshake are
//!   identical and only the token string differs. Each backend bakes
//!   these tokens into the kernel command line at VM-create time.
//!
//! No-args dispatch: if invoked with no argv (the kernel's
//! `init=`/`rdinit=/sbin/proxenos-init` path, which calls init
//! with empty argv) AND `/proc/cmdline` carries a VM transport
//! (`proxenos.transport=vsock` or `=hvsock`), default to `--daemon`
//! mode. This is how a VM guest enters the daemon loop without the
//! kernel needing to pass argv via the `--` separator.
//!
//! Milestone 4.4b: BEFORE either dispatch, the entrypoint applies
//! a landlock ruleset derived from two env vars:
//! `PROXENOS_LANDLOCK_RO_PATHS` (colon-separated; granted
//! `Read|Execute`) and `PROXENOS_LANDLOCK_RW_PATHS` (granted every
//! ABI-5 right but `MakeChar`/`MakeBlock`). Empty / unset env => no
//! restriction. Errors
//! abort with exit 64. The macOS VM path leaves both env vars
//! unset (the VM boundary is the isolation; landlock would be
//! redundant inside the guest), so the landlock pass becomes a
//! no-op there.
//!
//! Statically linked via `--target {x86_64,aarch64}-unknown-linux-musl`
//! plus the `+crt-static` rustflag in this crate's `.cargo/config.toml`.
//! That gives us a position-independent ELF with no dynamic-linker
//! dependency, runnable inside any kernel 3.2+ regardless of host
//! libc. The `landlock` crate is pure-Rust over `libc::syscall`;
//! the vsock connect uses raw libc; the static-pie build is
//! preserved.

#![cfg(target_os = "linux")]

use crate::egress_connect::egress_connect_handshake;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::Command;

pub fn run() {
    // Data-plane self-tests (v1.0/phase-12 M12.5a) dispatch BEFORE the PID-1
    // mount/env/landlock prelude below. They are exec'd as a CHILD of the
    // in-guest daemon to probe the per-UVM egress/inference data-planes the
    // backend installs in create(), so they must NOT re-run the boot-time
    // mount/landlock setup; they read only the cmdline transport. Both exit.
    match std::env::args().nth(1).as_deref() {
        Some("--egress-selftest") => run_egress_selftest(),
        Some("--inference-selftest") => run_inference_selftest(),
        // gortyn/3.2: ssh's ProxyCommand. Dispatched here, not in the
        // `<cmd>` arm below, so it neither re-runs the mount/landlock
        // prelude from the inherited PROXENOS_LANDLOCK_* env nor gets
        // exec'd as a command named "--egress-connect".
        Some("--egress-connect") => {
            let args: Vec<String> = std::env::args().skip(2).collect();
            run_egress_connect(&args)
        }
        _ => {}
    }
    // Realize the per-sandbox virtio-fs / tmpfs mounts the AVF backend
    // declared on the kernel cmdline, BEFORE landlock (so a ruleset
    // could constrain the mounted paths) and before any exec. No-op on
    // the Linux container path. A mount failure aborts (exit 64) rather
    // than serve a workload missing its workspace.
    // The one exception is an HCS guest with shared folders: it mounts after
    // proxd's answer to its hello (`daemon_main`).
    if !mounts_after_ready(&parse_cmdline(&read_proc_cmdline())) {
        mount_shares_or_exit();
    }
    // Apply the literal spec env the AVF backend declared as
    // `proxenos.env.<i>=` cmdline tokens. Raw `NAME=value` cmdline
    // entries do NOT survive into PID 1's environment on a Debian
    // initramfs boot (run-init constructs its own env), so the tokens
    // are namespaced like the mount plan and applied here — before the
    // control loop, while the process is still single-threaded. No-op
    // on the Linux container path (libcontainer carries the OCI env).
    if let Err(e) = apply_env_from_cmdline(&read_proc_cmdline()) {
        eprintln!("proxenos-agent-entrypoint: env setup failed: {e}");
        std::process::exit(64);
    }
    // future/0195: the exec cgroup (the memory ceiling, and the spec's
    // `pids_max` when passed) on the Firecracker and macOS guests. Here,
    // before landlock (which would deny the cgroup writes) and the in-guest
    // seccomp (which denies mount(2)), while still single-threaded.
    apply_exec_cgroup_from_cmdline();
    // byzantion/8.2: the Firecracker micro-VM guest arms the FULL in-guest
    // MAC stack itself — there is no OCI runtime inside the VM to install
    // no_new_privs + seccomp the way libcontainer does on the container
    // tier. The backend signals this with the `proxenos.seccomp=allowlist`
    // cmdline token; the AVF (macOS) and HCS (Windows) backends never emit
    // it, so their VM-boundary-only posture (no in-guest seccomp) is
    // unchanged (`docs/future/0011`). NO_NEW_PRIVS is set here, BEFORE the
    // landlock pass — an unprivileged `landlock_restrict_self` requires it,
    // and on this path (unlike the container tier) nothing else has set it —
    // and the seccomp filter itself is installed AFTER landlock (so the
    // landlock_* syscalls, which the allow-list permits, are not needed to
    // build the ruleset first). Still single-threaded here, so the filter
    // covers every thread and exec'd child spawned later.
    //
    // x86_64 ONLY: the Firecracker tier is x86_64 (aarch64-linux Firecracker
    // is future/0051), and the seccomp allow-list is an x86_64 syscall-number
    // table — so the applier is compiled only for that arch. The same
    // entrypoint binary is ALSO cross-built to aarch64-musl for the macOS AVF
    // guest, which never emits the seccomp token, so gating the applier out
    // there costs nothing and keeps the aarch64 build (no `SYS_pause` etc.)
    // compiling. `landlock` stays arch-agnostic below (a no-op on AVF, where
    // no landlock env is emitted).
    #[cfg(target_arch = "x86_64")]
    let arm_in_guest_mac = seccomp_allowlist_requested();
    #[cfg(target_arch = "x86_64")]
    if arm_in_guest_mac && let Err(e) = crate::seccomp_filter::set_no_new_privs() {
        eprintln!("proxenos-agent-entrypoint: no_new_privs setup failed: {e}");
        std::process::exit(64);
    }
    if let Err(e) = apply_landlock_from_env() {
        eprintln!("proxenos-agent-entrypoint: landlock setup failed: {e}");
        std::process::exit(64);
    }
    #[cfg(target_arch = "x86_64")]
    if arm_in_guest_mac && let Err(e) = crate::seccomp_filter::apply_allowlist() {
        eprintln!("proxenos-agent-entrypoint: seccomp setup failed: {e}");
        std::process::exit(64);
    }
    let args: Vec<String> = std::env::args().collect();
    let explicit = args.get(1).map(String::as_str);
    match explicit {
        Some("--daemon") => run_daemon(),
        Some(cmd) => run_argv(cmd, &args[2..]),
        None => {
            // No argv: the kernel's `init=`/`rdinit=` path lands here.
            // If /proc/cmdline says we're on a VM path (AVF vsock / HCS
            // hvsock), default to --daemon. Otherwise treat as a usage error.
            let cmdline = read_proc_cmdline();
            if is_vm_transport(&parse_cmdline(&cmdline)) {
                run_daemon();
            } else {
                eprintln!(
                    "usage: proxenos-agent-entrypoint --daemon\n\
                     usage: proxenos-agent-entrypoint <cmd> [args...]"
                );
                std::process::exit(2);
            }
        }
    }
}

/// The standard OCI default device nodes (the default `linux.devices`
/// set every container runtime provisions): world-rw character devices
/// libcontainer sets up in every sandbox's `/dev`. They sit under `/`,
/// which the landlock ruleset grants **read-only** — so without an
/// explicit rule a rootless sandbox can READ them but not WRITE them,
/// and any program that opens one `O_RDWR` fails with `EACCES`. `git`
/// opens `/dev/null` `O_RDWR` at startup and aborts otherwise, and
/// `cmd > /dev/null` (the single most common `/dev/null` use) opens it
/// `O_WRONLY|O_TRUNC`. [`apply_landlock_from_env`] grants file-RW (+
/// truncate) on exactly this fixed set. Reads already pass via the `/`
/// RO rule; this only adds write to nodes the kernel already exposes
/// world-writable, where write/truncate is a no-op (`/dev/null`,
/// `/dev/zero`, `/dev/full`) or appends entropy (`/dev/random`,
/// `/dev/urandom`) or hits the controlling terminal (`/dev/tty`) — so it
/// widens nothing escapable. Every OTHER path under `/dev` stays
/// write-denied by the RO `/` rule.
///
/// `/dev/tty` is what ssh, git and less open `O_RDWR` to prompt on the
/// terminal of an attach. Its rule needs an `O_PATH` descriptor
/// ([`landlock_path_fd`]): PID 1 has no controlling terminal, so a real
/// open of `/dev/tty` fails `ENXIO`, and the grant was silently skipped on
/// both Linux tiers until #459's review.
///
/// `/dev/pts` is the one DIRECTORY in the set (the per-container devpts
/// instance the OCI spec mounts; see `oci_spec.rs::build_mounts`). PTY
/// attach (v1.0/8.1) opens `/dev/ptmx` (→ `pts/ptmx`) and each slave
/// `/dev/pts/<n>` `O_RDWR` and drives them with the terminal control
/// ioctls; the file-RW+IoctlDev rule on the directory covers the whole
/// subtree, including the slaves the kernel creates after the ruleset is
/// applied (landlock evaluates the path hierarchy at open time). Without
/// it, `openpty` fails `EACCES`/`EPERM` under the RO `/` rule (the open
/// is write-denied; the ioctls are device-ioctl-denied on ABI 5) — both
/// live-found at the youki PTY twin (the AVF guest needs no landlock, so
/// only the container path hit it). The subtree holds only pty devices,
/// so the grant widens nothing beyond the terminal the client attached.
const DEFAULT_WRITABLE_DEVICES: &[&str] = &[
    "/dev/null",
    "/dev/zero",
    "/dev/full",
    "/dev/random",
    "/dev/urandom",
    "/dev/tty",
    "/dev/pts",
];

/// Apply the landlock ruleset derived from env vars.
///
/// Reads `PROXENOS_LANDLOCK_RO_PATHS` and
/// `PROXENOS_LANDLOCK_RW_PATHS` (each colon-separated); empty/unset
/// vars produce no restriction (permits dev paths that don't set
/// them, and the macOS AVF VM path where the VM boundary is the
/// isolation). Both vars present and non-empty triggers a landlock
/// ruleset that grants `Read|Execute` on RO paths, every right
/// but `MakeChar`/`MakeBlock` on RW paths, and rejects everything else.
///
/// Verifies `PR_GET_NO_NEW_PRIVS` is set first — the kernel
/// requires NNP to call `landlock_restrict_self`, and Proxenos
/// always sets NNP via the OCI spec
/// (`crates/proxenos-sandbox/src/backend/oci_spec.rs:109`). If NNP
/// is somehow unset, abort: a libcontainer regression that
/// silently dropped NNP would catastrophically widen the sandbox
/// boundary.
fn apply_landlock_from_env() -> Result<(), String> {
    use landlock::{
        ABI, Access, AccessFs, CompatLevel, Compatible, PathBeneath, Ruleset, RulesetAttr,
        RulesetCreatedAttr, RulesetStatus,
    };

    let ro = std::env::var("PROXENOS_LANDLOCK_RO_PATHS").unwrap_or_default();
    let rw = std::env::var("PROXENOS_LANDLOCK_RW_PATHS").unwrap_or_default();
    if ro.is_empty() && rw.is_empty() {
        // No env => caller opts out (development / non-sandboxed
        // direct runs, and the macOS AVF VM path). The seccomp
        // profile + masked paths still apply via libcontainer on
        // the Linux path; the VM boundary applies on the macOS path.
        return Ok(());
    }

    // SAFETY: prctl(PR_GET_NO_NEW_PRIVS) takes no pointer arguments
    // and returns 1 if NNP is set, 0 otherwise. No invariants to
    // uphold beyond passing valid constants.
    let nnp = unsafe { libc::prctl(libc::PR_GET_NO_NEW_PRIVS, 0, 0, 0, 0) };
    if nnp != 1 {
        return Err(format!(
            "PR_GET_NO_NEW_PRIVS expected 1 (NNP set), got {nnp}; \
             refusing to apply landlock"
        ));
    }

    // Request the broadest ruleset the running kernel supports, in
    // best-effort mode so newer restrictions are honoured where present
    // and silently dropped (not an error) on older kernels. The one that
    // matters for rootfs-RO is `AccessFs::Truncate` (landlock ABI 3 /
    // kernel 6.2): without it, `truncate(path, 0)` can modify a file that
    // is otherwise "read-only" by ruleset. The container rootfs is a
    // read-only mount in both modes (docs/future/0277), which denies that
    // truncate and the metadata writes landlock cannot restrict (chmod,
    // chown, utime, xattrs) before landlock is asked. Truncate (like
    // WriteFile) still applies on the writable mounts beneath `/` that the
    // ruleset holds read-only, `/proc` and `/dev`; `landlock_blocks_proc_truncate`
    // pins it on `/proc`. Below ABI 3 a truncate there is not denied; the
    // posture names no caveat for it on the ASSUMPTION (not measured per
    // file) that those mounts hold only procfs and device files, whose
    // truncate changes no stored data (the spec mounts no `/dev/shm`).
    // See docs/architecture/invariants.md ("The sandbox rootfs is a read-only
    // mount in both modes").
    let abi = ABI::V5;
    let ro_access = AccessFs::Execute | AccessFs::ReadFile | AccessFs::ReadDir;
    let rw_access = rw_path_access(abi);
    // File-applicable rights for the standard /dev nodes (see
    // DEFAULT_WRITABLE_DEVICES): ReadFile|WriteFile covers `O_RDWR`
    // (git's startup open), Truncate covers the `O_TRUNC` that shell
    // `> /dev/null` redirection requires, and IoctlDev covers device
    // ioctls — which landlock ABI 5 (kernel >= 6.10) newly gates. PTY
    // attach (v1.0/8.1) drives the ptmx + slaves under /dev/pts with
    // TIOCSPTLCK / TIOCGPTN / TIOCSWINSZ (and the child claims the slave
    // as its controlling terminal via TIOCSCTTY); an interactive shell
    // ioctls its terminal. Without IoctlDev the `open` succeeds but the
    // first ioctl `EPERM`s (live-found at the youki PTY twin). All four
    // are file-applicable (the crate's ACCESS_FILE set, no directory
    // rights), so the rule is valid on a char-device fd AND cascades over
    // the /dev/pts directory subtree — covering the slaves the kernel
    // creates after restrict_self (directory rights would `EINVAL`).
    // Truncate / IoctlDev are best-effort-dropped below ABI 3 / ABI 5.
    let dev_access =
        AccessFs::ReadFile | AccessFs::WriteFile | AccessFs::Truncate | AccessFs::IoctlDev;
    let mut rs = Ruleset::default()
        .set_compatibility(CompatLevel::BestEffort)
        .handle_access(AccessFs::from_all(abi))
        .map_err(|e| format!("handle_access: {e}"))?
        .create()
        .map_err(|e| format!("create: {e}"))?;
    for p in ro.split(':').filter(|s| !s.is_empty()) {
        rs = rs
            .add_rule(PathBeneath::new(
                landlock_path_fd(p).map_err(|e| format!("open ro {p}: {e}"))?,
                ro_access,
            ))
            .map_err(|e| format!("add_rule ro {p}: {e}"))?;
    }
    for p in rw.split(':').filter(|s| !s.is_empty()) {
        rs = rs
            .add_rule(PathBeneath::new(
                landlock_path_fd(p).map_err(|e| format!("open rw {p}: {e}"))?,
                rw_access,
            ))
            .map_err(|e| format!("add_rule rw {p}: {e}"))?;
    }
    // Grant file-RW on the standard /dev nodes so ordinary tools (git
    // opens /dev/null O_RDWR; everything redirects to it) work in a
    // rootless sandbox where the RO `/` rule otherwise blocks the write.
    // A node the runtime didn't provide is skipped, never fatal — these
    // are best-effort runtime constants, not spec-required mounts. Any
    // other failure is still a skip, but loud: it is a grant that should
    // have been there (`/dev/tty` was skipped quietly for months).
    for dev in DEFAULT_WRITABLE_DEVICES {
        match landlock_path_fd(dev) {
            Ok(fd) => {
                rs = rs
                    .add_rule(PathBeneath::new(fd, dev_access))
                    .map_err(|e| format!("add_rule dev {dev}: {e}"))?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                eprintln!("proxenos-agent-entrypoint: landlock: skipping absent device {dev}");
            }
            Err(e) => {
                eprintln!(
                    "proxenos-agent-entrypoint: WARN: landlock: no grant for device {dev}, \
                     its open failed: {e}"
                );
            }
        }
    }
    let status = rs
        .restrict_self()
        .map_err(|e| format!("restrict_self: {e}"))?;

    // Fail closed. A ruleset error already returned above; this catches
    // the remaining hole: best-effort mode yields `NotEnforced` when the
    // kernel lacks landlock entirely. A read-only rootfs mount still
    // confines the rootfs, so that is acceptable for root and the VM
    // tiers. A rootless container's rootfs is read-only too
    // (docs/future/0277), but its daemon sets PROXENOS_LANDLOCK_REQUIRED:
    // its writable mounts (`/dev`) rest on landlock, so it keeps refusing
    // (operator, 2026-10-18).
    let required = std::env::var("PROXENOS_LANDLOCK_REQUIRED").is_ok_and(|v| v == "1");
    let rootfs_ro = rootfs_is_read_only();
    if refuses_unenforced_landlock(
        status.ruleset == RulesetStatus::NotEnforced,
        required,
        rootfs_ro,
    ) {
        return Err(format!(
            "landlock not enforced (kernel lacks it), {}; refusing to serve execs \
             without filesystem confinement",
            if rootfs_ro {
                "and this rootless sandbox requires it"
            } else {
                "and rootfs is writable"
            }
        ));
    }
    Ok(())
}

/// The backstop's decision, apart from the syscalls that feed it: a
/// non-enforcing ruleset is refused where the daemon requires landlock
/// (rootless) or the rootfs is writable.
fn refuses_unenforced_landlock(not_enforced: bool, required: bool, rootfs_ro: bool) -> bool {
    not_enforced && (required || !rootfs_ro)
}

/// The rights a `PROXENOS_LANDLOCK_RW_PATHS` entry gets: every right `abi`
/// handles except `MakeChar` and `MakeBlock`. No tier can create a device
/// node anyway (`mknod`/`mknodat` are outside both seccomp allow-lists, and
/// a container exec has no `CAP_MKNOD`), and the VM tmpfs mounts are
/// `nodev`; leaving the two rights out keeps a writable path from ever
/// holding one, should the allow-list change.
fn rw_path_access(abi: landlock::ABI) -> landlock::BitFlags<landlock::AccessFs> {
    use landlock::{Access, AccessFs};
    AccessFs::from_all(abi) & !(AccessFs::MakeChar | AccessFs::MakeBlock)
}

/// An `O_PATH` descriptor for a landlock rule, opened without touching the
/// file (no device `open`, no read permission needed). Not
/// `landlock::PathFd::new`, which asks std for `O_PATH` through
/// `OpenOptions::custom_flags`: std masks custom flags with
/// `!libc::O_ACCMODE`, and on musl, the target of every guest build,
/// `O_ACCMODE` is `03 | O_SEARCH` with `O_SEARCH == O_PATH`. So that open
/// silently became `O_RDONLY`, a real open of the device, and `/dev/tty`
/// failed `ENXIO` in PID 1, which has no controlling terminal (found at
/// #459's review; `landlock_path_fd_is_o_path`).
fn landlock_path_fd(path: &str) -> io::Result<std::os::fd::OwnedFd> {
    let c_path = std::ffi::CString::new(path)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path holds a NUL byte"))?;
    // SAFETY: `c_path` is a valid NUL-terminated string that outlives the
    // call; `open(2)` only reads it. `O_PATH` needs no mode argument.
    let fd = unsafe { libc::open(c_path.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just returned by a successful `open(2)`, so it is a
    // valid descriptor nothing else owns.
    Ok(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) })
}

/// True if `/` is mounted read-only — the rootfs-RO backstop (every
/// container rootfs since docs/future/0277). Used by
/// [`apply_landlock_from_env`] to decide whether a non-enforced landlock
/// ruleset is acceptable where the daemon does not require landlock.
fn rootfs_is_read_only() -> bool {
    // SAFETY: `statvfs` fills a zeroed struct from a valid C path; we only
    // read the resulting `f_flag` bitfield on success.
    unsafe {
        let mut st: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c"/".as_ptr(), &mut st) == 0 {
            (st.f_flag & libc::ST_RDONLY) != 0
        } else {
            false
        }
    }
}

/// [`mount_shares_from_cmdline`], or the end of the guest: serving a workload
/// without its workspace is worse than refusing to boot.
fn mount_shares_or_exit() {
    if let Err(e) = mount_shares_from_cmdline() {
        eprintln!("proxenos-agent-entrypoint: mount setup failed: {e}");
        std::process::exit(64);
    }
}

/// Mount the virtio-fs shares + tmpfs scratch declared on the kernel
/// command line (AVF VM path only).
///
/// The macOS AVF backend has no libcontainer to apply the bind mounts
/// an OCI spec would carry, so it emits the per-sandbox mount plan as
/// kernel-cmdline tokens — `proxenos.mount.<i>=<tag>:<guest>:<ro|rw>`
/// for virtio-fs binds and `proxenos.tmpfs.<i>=<guest>:<size_bytes>`
/// for tmpfs scratch — which this realizes as PID 1, before any
/// `ExecRequest`. The mount points are pre-provisioned empty dirs baked
/// into the guest image (`/workspace`, `/scratch`), so `mount` overlays
/// them even though the rootdisk is mounted read-only.
///
/// No-op on the Linux container path: libcontainer sets up that
/// backend's mounts and the cmdline carries no `proxenos.mount.*`
/// tokens (identity is env-based), so the `transport=vsock` gate
/// returns early.
fn mount_shares_from_cmdline() -> Result<(), String> {
    let cmdline = read_proc_cmdline();
    let toks = parse_cmdline(&cmdline);
    // Only the kernel-cmdline VM paths (AVF vsock / HCS hvsock) carry mount tokens.
    if !is_vm_transport(&toks) {
        return Ok(());
    }

    // Every mount, ordered so a parent guest path mounts before any path
    // under it: a later mount hides whatever an earlier one left beneath its
    // point (a workspace share at `/root` mounted after a harness image at
    // `/root/.claude` would hide the image). The sort is stable, so equal
    // depths keep the kind order (image, virtio-fs, 9p, tmpfs) and each kind
    // its index order.
    for planned in plan_mounts(&toks)? {
        match planned {
            PlannedMount::Disk(disk) => mount_harness_image(&disk)?,
            PlannedMount::VirtioFs { tag, guest, flags } => {
                mount_one(tag, guest, "virtiofs", flags, None)?;
            }
            PlannedMount::NineP {
                port,
                aname,
                guest,
                ro,
            } => {
                // The host binds the listener before `InstanceStart`, so the dial
                // normally connects on the first try; a bounded retry absorbs a slow
                // host-side accept-loop spawn. Exhausting it falls into the same
                // fatal-mount posture as any other share (`run()` exits 64 — serving a
                // workload without its workspace is worse than refusing to boot).
                let sock = 'dial: {
                    for attempt in 0..5u32 {
                        match connect_vsock(DAEMON_VSOCK_CID, port) {
                            Ok(f) => break 'dial f,
                            Err(e) if attempt == 4 => {
                                return Err(format!(
                                    "9p share vsock connect (port {port}) failed after 5 attempts: {e}"
                                ));
                            }
                            Err(_) => std::thread::sleep(std::time::Duration::from_millis(200)),
                        }
                    }
                    unreachable!("the dial loop breaks on success or returns on the final failure")
                };
                let fd = sock.as_raw_fd();
                let flags = if ro { libc::MS_RDONLY } else { 0 };
                // `cache=mmap` is load-bearing, not tuning: `cache=none` refuses mmap,
                // and harness workloads execve/dlopen binaries out of the workspace
                // (esbuild, `.node` addons). `msize` is negotiated down by the server;
                // the 1 MiB hint is a ceiling.
                let data = format!(
                    "trans=fd,rfdno={fd},wfdno={fd},version=9p2000.L,msize=1048576,aname={aname},cache=mmap"
                );
                mount_one("9p", guest, "9p", flags, Some(&data))?;
                // The kernel `fget`s rfdno/wfdno during `mount(2)` and holds its own
                // references for the transport's lifetime, so closing our copy now does
                // not tear the connection down (the standard v9fs `trans=fd` contract).
                drop(sock);
            }
            PlannedMount::Tmpfs { guest, size } => {
                let data = format!("size={size}");
                // nosuid,nodev as on the container tier's tmpfs mounts
                // (`oci_spec.rs`): no setuid binary and no device node on a
                // writable scratch path. That covers the run dir, the
                // Firecracker `/tmp` and every spec tmpfs, on each VM tier
                // this prelude serves.
                mount_one(
                    "tmpfs",
                    guest,
                    "tmpfs",
                    libc::MS_NOSUID | libc::MS_NODEV,
                    Some(&data),
                )?;
            }
        }
    }

    Ok(())
}

/// One mount token, parsed: what [`mount_shares_from_cmdline`] mounts.
#[derive(Debug, PartialEq, Eq)]
enum PlannedMount<'a> {
    /// `proxenos.disk.<i>`: the recipe's harness image.
    Disk(DiskToken<'a>),
    /// `proxenos.mount.<i>=<tag>:<guest>:<ro|rw>`.
    VirtioFs {
        tag: &'a str,
        guest: &'a str,
        flags: libc::c_ulong,
    },
    /// `proxenos.mount9p.<i>=<port>:<aname>:<guest>:<ro|rw>`.
    NineP {
        port: u32,
        aname: &'a str,
        guest: &'a str,
        ro: bool,
    },
    /// `proxenos.tmpfs.<i>=<guest>:<size_bytes>`.
    Tmpfs { guest: &'a str, size: &'a str },
}

impl PlannedMount<'_> {
    fn guest(&self) -> &str {
        match self {
            Self::Disk(d) => d.guest,
            Self::VirtioFs { guest, .. }
            | Self::NineP { guest, .. }
            | Self::Tmpfs { guest, .. } => guest,
        }
    }
}

/// Parse every mount token and order them parent-first: by the guest path's
/// component count, stable over the kind order and each kind's index order.
fn plan_mounts<'a>(toks: &HashMap<&'a str, &'a str>) -> Result<Vec<PlannedMount<'a>>, String> {
    let mut planned = Vec::new();
    let mut disks = prefixed_tokens(toks, "proxenos.disk.");
    disks.sort_by_key(|(i, _)| *i);
    for (_, spec) in disks {
        planned.push(PlannedMount::Disk(parse_disk_token(spec)?));
    }
    // `rsplit_once` peels `:<mode>` off the right so a guest path may itself
    // contain ':' (the tag is a generated `proxenos_mount_<i>` with neither
    // ':' nor whitespace).
    let mut binds = prefixed_tokens(toks, "proxenos.mount.");
    binds.sort_by_key(|(i, _)| *i);
    for (_, spec) in binds {
        let (tag, rest) = spec
            .split_once(':')
            .ok_or_else(|| format!("malformed proxenos.mount token: {spec:?}"))?;
        let (guest, mode) = rest
            .rsplit_once(':')
            .ok_or_else(|| format!("malformed proxenos.mount token: {spec:?}"))?;
        let flags = match mode {
            "ro" => libc::MS_RDONLY,
            "rw" => 0,
            other => return Err(format!("bad mount mode {other:?} in token {spec:?}")),
        };
        planned.push(PlannedMount::VirtioFs { tag, guest, flags });
    }
    let mut shares9p = prefixed_tokens(toks, "proxenos.mount9p.");
    shares9p.sort_by_key(|(i, _)| *i);
    for (_, spec) in shares9p {
        let (port, aname, guest, ro) = parse_mount9p_token(spec)?;
        planned.push(PlannedMount::NineP {
            port,
            aname,
            guest,
            ro,
        });
    }
    let mut tmpfs = prefixed_tokens(toks, "proxenos.tmpfs.");
    tmpfs.sort_by_key(|(i, _)| *i);
    for (_, spec) in tmpfs {
        let (guest, size) = spec
            .rsplit_once(':')
            .ok_or_else(|| format!("malformed proxenos.tmpfs token: {spec:?}"))?;
        planned.push(PlannedMount::Tmpfs { guest, size });
    }
    planned.sort_by_key(|m| std::path::Path::new(m.guest()).components().count());
    Ok(planned)
}

/// One `proxenos.disk.<i>` token: a block device the HOST attached and named
/// (never probed for), the guest mount point, and — on `new` only — the
/// filesystem UUID and hash seed the host chose for this image.
#[derive(Debug, PartialEq, Eq)]
struct DiskToken<'a> {
    dev: &'a str,
    guest: &'a str,
    format: Option<DiskFormat>,
}

#[derive(Debug, PartialEq, Eq)]
struct DiskFormat {
    fs_uuid: [u8; 16],
    hash_seed: String,
    fs_uuid_text: String,
}

/// Parse a disk token. The guest path carries no `:` (the create doors'
/// guest-path validation), and a device node is `/dev/<lowercase alnum>`.
fn parse_disk_token(spec: &str) -> Result<DiskToken<'_>, String> {
    let bad = || format!("malformed proxenos.disk token: {spec:?}");
    let mut parts = spec.split(':');
    let dev = parts.next().ok_or_else(bad)?;
    let guest = parts.next().ok_or_else(bad)?;
    let mode = parts.next().ok_or_else(bad)?;
    let name = dev.strip_prefix("/dev/").ok_or_else(bad)?;
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        || !guest.starts_with('/')
    {
        return Err(bad());
    }
    let format = match (mode, parts.next(), parts.next()) {
        ("old", None, None) => None,
        ("new", Some(uuid), Some(seed)) => Some(DiskFormat {
            fs_uuid: parse_uuid_bytes(uuid).ok_or_else(bad)?,
            hash_seed: parse_uuid_bytes(seed)
                .map(|_| seed.to_owned())
                .ok_or_else(bad)?,
            fs_uuid_text: uuid.to_owned(),
        }),
        _ => return Err(bad()),
    };
    if parts.next().is_some() {
        return Err(bad());
    }
    Ok(DiskToken { dev, guest, format })
}

/// A canonical lowercase hyphenated UUID's 16 bytes.
fn parse_uuid_bytes(text: &str) -> Option<[u8; 16]> {
    let bytes = text.as_bytes();
    if bytes.len() != 36 {
        return None;
    }
    let mut out = [0u8; 16];
    let mut n = 0;
    for (i, &b) in bytes.iter().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return None;
            }
            continue;
        }
        let v = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            _ => return None,
        };
        out[n / 2] |= if n % 2 == 0 { v << 4 } else { v };
        n += 1;
    }
    Some(out)
}

/// The ext4 superblock starts 1024 bytes in; its magic is a little-endian
/// `0xEF53` at +0x38 and its UUID 16 bytes at +0x68.
const EXT4_SUPERBLOCK: usize = 1024;
const EXT4_MAGIC_AT: usize = EXT4_SUPERBLOCK + 0x38;
const EXT4_UUID_AT: usize = EXT4_SUPERBLOCK + 0x68;

/// Whether `head` (the device's first 2 KiB) holds an ext4 superblock with
/// exactly `uuid` — this launch's own format, met again when a guest reset
/// rebooted the VM in place with the same cmdline (D18). This can only SKIP
/// a format the host asked for; content never starts one.
fn already_formatted_by_this_launch(head: &[u8], uuid: &[u8; 16]) -> bool {
    head.len() >= EXT4_UUID_AT + 16
        && head[EXT4_MAGIC_AT..EXT4_MAGIC_AT + 2] == [0x53, 0xEF]
        && head[EXT4_UUID_AT..EXT4_UUID_AT + 16] == uuid[..]
}

/// The ext4 mount options of a harness image: remount read-only on an error
/// rather than keep writing a damaged filesystem, and a 1 s journal commit
/// (the operator's window-shrink ruling, 2026-10-20) so an unflushed death
/// loses at most about a second of metadata. A virtio-pmem device (the
/// Firecracker pmem arm) mounts DAX, so data skips the guest page cache.
fn harness_image_mount_data(dev: &str) -> &'static str {
    if is_pmem(dev) {
        "errors=remount-ro,commit=1,dax=always"
    } else {
        "errors=remount-ro,commit=1"
    }
}

fn is_pmem(dev: &str) -> bool {
    dev.starts_with("/dev/pmem")
}

/// The guest-wide dirty-page writeback a block-device harness image runs
/// under (the window-shrink ruling's B1b, 2026-10-20): dirty data older
/// than 1 s is written back, checked every 0.5 s, so an unflushed death
/// loses about a second instead of the default ~30 s. A pmem image (DAX)
/// keeps no dirty page cache and leaves the defaults.
const IMAGE_WRITEBACK_SYSCTLS: [(&str, &str); 2] = [
    ("/proc/sys/vm/dirty_expire_centisecs", "100"),
    ("/proc/sys/vm/dirty_writeback_centisecs", "50"),
];

/// The harness image mounts' descriptors, kept open for `syncfs(2)` on every
/// exit of this init and on each flush request. A fixed array of atomics so
/// the termination signal handler can read it async-signal-safely.
static HARNESS_IMAGE_FDS: [std::sync::atomic::AtomicI32; 4] = [
    std::sync::atomic::AtomicI32::new(-1),
    std::sync::atomic::AtomicI32::new(-1),
    std::sync::atomic::AtomicI32::new(-1),
    std::sync::atomic::AtomicI32::new(-1),
];

/// `syncfs(2)` every harness image mount; the first error, if any.
/// Async-signal-safe: atomics and one raw syscall per mount.
fn sync_harness_images() -> Result<(), i32> {
    let mut first = Ok(());
    for slot in &HARNESS_IMAGE_FDS {
        let fd = slot.load(std::sync::atomic::Ordering::Acquire);
        if fd < 0 {
            continue;
        }
        // SAFETY: `syncfs` takes a descriptor this process opened and never
        // closes (it lives for the init's life); it only flushes that
        // filesystem and returns -1 + errno on failure.
        if unsafe { libc::syncfs(fd) } != 0 && first.is_ok() {
            first = Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(0));
        }
    }
    first
}

/// Format (on the host's `new` only), check and mount one harness image,
/// then keep a descriptor on it for the syncs. Every failure fails the boot
/// (exit 64 in `run()`), naming "delete it to reset": the host never sees
/// this text, so its own refusal names the image path.
fn mount_harness_image(disk: &DiskToken<'_>) -> Result<(), String> {
    let name = &disk.dev["/dev/".len()..];
    let ro = std::fs::read_to_string(format!("/sys/block/{name}/ro"))
        .map_err(|e| format!("harness image device {}: {e}", disk.dev))?;
    if ro.trim() != "0" {
        return Err(format!(
            "harness image device {} is read-only; refusing to mount it",
            disk.dev
        ));
    }
    if let Some(format) = &disk.format {
        let mut head = [0u8; 2048];
        let read = {
            use std::io::Read;
            std::fs::File::open(disk.dev).and_then(|mut f| f.read_exact(&mut head))
        };
        let replayed = read.is_ok() && already_formatted_by_this_launch(&head, &format.fs_uuid);
        if !replayed {
            run_tool(
                "/usr/sbin/mke2fs",
                &[
                    "-q",
                    "-F",
                    "-t",
                    "ext4",
                    "-U",
                    &format.fs_uuid_text,
                    "-E",
                    &format!("hash_seed={}", format.hash_seed),
                    disk.dev,
                ],
                &[0],
            )?;
        }
    }
    // Preen before every mount: 0 = clean, 1 = repaired, 2 = repaired and a
    // reboot advised (nothing is mounted yet, so nothing to reboot).
    run_tool("/usr/sbin/e2fsck", &["-p", disk.dev], &[0, 1, 2])?;
    mount_one(
        disk.dev,
        disk.guest,
        "ext4",
        libc::MS_NOSUID | libc::MS_NODEV,
        Some(harness_image_mount_data(disk.dev)),
    )?;
    if !is_pmem(disk.dev) {
        for (path, value) in IMAGE_WRITEBACK_SYSCTLS {
            std::fs::write(path, value).map_err(|e| format!("{path}: {e}"))?;
        }
    }
    let dir = std::fs::File::open(disk.guest)
        .map_err(|e| format!("harness image mount {}: {e}", disk.guest))?;
    let slot = HARNESS_IMAGE_FDS
        .iter()
        .find(|s| s.load(std::sync::atomic::Ordering::Acquire) < 0)
        .ok_or_else(|| "more harness images than this guest serves".to_string())?;
    // Kept open for the init's life: the syncs need a descriptor on the
    // filesystem, and the signal handler cannot open one.
    use std::os::fd::IntoRawFd;
    slot.store(dir.into_raw_fd(), std::sync::atomic::Ordering::Release);
    Ok(())
}

/// Run a disk tool by its absolute path, without this process's environment: on an HCS
/// guest with shared folders the mounts come after `apply_env_from_cmdline`, so the
/// environment holds the sandbox's own variables by then.
fn run_tool(program: &str, args: &[&str], ok: &[i32]) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .env_clear()
        .status()
        .map_err(|e| format!("{program}: {e}"))?;
    match status.code() {
        Some(code) if ok.contains(&code) => Ok(()),
        _ => Err(format!(
            "{program} {} failed ({status}): the harness image may be damaged; delete it to reset",
            args.join(" ")
        )),
    }
}

/// Apply the literal spec env the AVF backend declared as
/// `proxenos.env.<i>=<NAME>=<value>` kernel-cmdline tokens (the same
/// namespaced-token scheme as the mount plan; values must be
/// whitespace-free, which the backend's cmdline carry already
/// requires). Raw `NAME=value` cmdline entries are consumed by the
/// initramfs boot and never reach PID 1's environment, so the env that
/// execs must inherit (the recipe-injected endpoint vars, PATH) rides
/// these tokens instead. Sorted by index; later entries win on a
/// duplicate name (`set_var` overwrites).
///
/// No-op on the Linux container path (no `proxenos.transport=vsock`):
/// libcontainer delivers that backend's env through the OCI process
/// spec.
fn apply_env_from_cmdline(cmdline: &str) -> Result<(), String> {
    let toks = parse_cmdline(cmdline);
    if !is_vm_transport(&toks) {
        return Ok(());
    }
    let mut entries = prefixed_tokens(&toks, "proxenos.env.");
    entries.sort_by_key(|(i, _)| *i);
    for (_, spec) in entries {
        let (name, value) = spec
            .split_once('=')
            .ok_or_else(|| format!("malformed proxenos.env token: {spec:?}"))?;
        if name.is_empty() {
            return Err(format!("malformed proxenos.env token: {spec:?}"));
        }
        // SAFETY: std::env::set_var mutates a process-global table that
        // is not thread-safe; `run()` calls this before the control
        // loop spawns any thread, so the process is single-threaded
        // here (the same argument as the CredentialEnv set_var).
        unsafe {
            std::env::set_var(name, value);
        }
    }
    Ok(())
}

/// The cgroup every exec child joins on the Firecracker and macOS guests
/// (future/0195): a memory ceiling, and `pids.max = n` when the backend
/// passed `proxenos.pids_max=<n>`, over the execs and everything they fork.
/// PID 1 and its own threads stay outside it, so a process tree that holds
/// the limit cannot stop the next exec from being spawned (a fork is refused
/// at the limit, a migration into the cgroup is not), which the container
/// tier, where init shares the cgroup, cannot say.
///
/// Enforced on Firecracker only. There an exec has no capability (future/0182)
/// and the in-guest landlock leaves `/sys` read-only, so it can neither raise
/// the limits nor move itself out. On macOS the cgroup is ADVISORY: an exec
/// is guest root with every capability and no landlock or seccomp (the
/// deferred in-guest posture of future/0011), so it can rewrite `pids.max` or
/// `memory.max` or leave the cgroup. It still stops a runaway that does not
/// go looking for it, which is the case it was measured against.
const EXEC_CGROUP: &str = "/sys/fs/cgroup/proxenos-exec";

/// What the exec cgroup's `memory.max` leaves the rest of the guest: the
/// kernel and PID 1, which must stay able to answer the next exec. Without a
/// memory ceiling a task limit cannot keep a small guest alive: a runaway of
/// 2 MB processes in a seeded 4 GiB AVF guest at `pids.max` 4,096 froze it
/// (one exec took 597 s, 26 MB free); with the ceiling at MemTotal − 256 MiB
/// the same runaway is OOM-killed inside the cgroup, the slowest exec took
/// 21 s and the guest was back to one task 1.1 s after a kill. A 512 MiB
/// reserve measured no better, and a seeded tokio build and test run were
/// unchanged under the ceiling (2026-10-13, rr-t7b). A guest under 2 GiB
/// keeps an eighth of its RAM instead ([`exec_memory_ceiling`]), so a
/// test-sized guest is not capped at nothing; that bound is a guard, not a
/// measurement.
const EXEC_MEMORY_RESERVE_BYTES: u64 = 256 << 20;

/// The exec cgroup's `memory.max` for a guest of `total` bytes: all but
/// [`EXEC_MEMORY_RESERVE_BYTES`], or all but an eighth on a guest under
/// 2 GiB.
fn exec_memory_ceiling(total: u64) -> u64 {
    total - EXEC_MEMORY_RESERVE_BYTES.min(total / 8)
}

/// `EXEC_CGROUP/cgroup.procs`, opened before landlock arms and kept for
/// PID 1's life; each exec child writes "0" to it in `pre_exec`
/// ([`join_exec_cgroup`]). cgroup v2 checks a migration against the
/// credentials the file was OPENED with (kernel 5.16+), so the write still
/// works after the Firecracker capability drop. Set at most once, in the
/// single-threaded prelude; unset means no exec cgroup (the HCS guest, the
/// container tier, or a guest whose kernel has neither controller).
static EXEC_CGROUP_PROCS: std::sync::OnceLock<std::fs::File> = std::sync::OnceLock::new();

/// Set up the exec cgroup on the Firecracker and macOS guests (transport
/// `vsock`): always the memory ceiling (see `EXEC_MEMORY_RESERVE_BYTES`),
/// which the guest derives from its own RAM, and `pids.max` when the backend
/// passed a `proxenos.pids_max` token. The token is an internal
/// daemon-to-guest carrier between one proxd and the guest image built into
/// it: an absent token means no task limit, never no memory ceiling, so a
/// recipe without `pids_max` still cannot freeze its guest. The HCS guest
/// (`hvsock`) gets neither yet: its kernel's controllers are unchecked
/// (future/0195). A guest that cannot apply one (no controller in its
/// kernel) says so on the console and serves without it: both protect the
/// guest from its own workload, and a guest that refused to boot over them
/// would turn a kernel gap into an outage.
fn apply_exec_cgroup_from_cmdline() {
    let cmdline = read_proc_cmdline();
    let toks = parse_cmdline(&cmdline);
    if toks.get("proxenos.transport") != Some(&"vsock") {
        return;
    }
    let pids_max = toks
        .get("proxenos.pids_max")
        .and_then(|raw| match raw.parse::<u32>() {
            Ok(n) => Some(n),
            Err(_) => {
                eprintln!(
                    "proxenos-agent-entrypoint: bad proxenos.pids_max value {raw:?}; no task limit"
                );
                None
            }
        });
    match setup_exec_cgroup(pids_max) {
        Ok(procs) => {
            let _ = EXEC_CGROUP_PROCS.set(procs);
        }
        Err(e) => eprintln!(
            "proxenos-agent-entrypoint: exec cgroup NOT set up: {e}; execs run without a \
             task limit or a memory ceiling"
        ),
    }
}

fn setup_exec_cgroup(pids_max: Option<u32>) -> Result<std::fs::File, String> {
    let root = std::path::Path::new("/sys/fs/cgroup");
    // Neither guest's boot mounts cgroup2 (no systemd); sysfs provides the
    // mountpoint whenever the kernel has cgroups.
    if !root.join("cgroup.controllers").exists() {
        mount_one(
            "cgroup2",
            "/sys/fs/cgroup",
            "cgroup2",
            libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC,
            None,
        )?;
    }
    let controllers = std::fs::read_to_string(root.join("cgroup.controllers"))
        .map_err(|e| format!("read cgroup.controllers: {e}"))?;
    let has = |c: &str| controllers.split_whitespace().any(|x| x == c);
    let pids = match pids_max {
        Some(n) if has("pids") => Some(n),
        Some(n) => {
            eprintln!(
                "proxenos-agent-entrypoint: pids limit {n} NOT applied: the guest kernel has \
                 no pids controller; execs run without it"
            );
            None
        }
        None => None,
    };
    // Each limit stands without the other: the pids enable fails the setup
    // as before, the memory enable is best-effort with one console line.
    if pids.is_none() && !has("memory") {
        return Err(format!(
            "nothing to apply (cgroup.controllers: {:?})",
            controllers.trim()
        ));
    }
    let memory = enable_exec_controllers(
        |c| std::fs::write(root.join("cgroup.subtree_control"), c),
        pids.is_some(),
        has("memory"),
    )?;
    match std::fs::create_dir(EXEC_CGROUP) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(format!("mkdir {EXEC_CGROUP}: {e}")),
    }
    let cg = std::path::Path::new(EXEC_CGROUP);
    if let Some(max) = pids {
        std::fs::write(cg.join("pids.max"), max.to_string())
            .map_err(|e| format!("write pids.max = {max}: {e}"))?;
    }
    if memory && let Err(e) = cap_exec_memory(cg) {
        eprintln!("proxenos-agent-entrypoint: exec memory ceiling NOT applied: {e}");
    }
    // std opens O_CLOEXEC: no exec inherits a writable cgroup descriptor.
    std::fs::OpenOptions::new()
        .write(true)
        .open(cg.join("cgroup.procs"))
        .map_err(|e| format!("open cgroup.procs: {e}"))
}

/// Enable the exec cgroup's controllers in the root's `subtree_control`
/// through `write`: `+pids` first when a limit is to apply (its failure fails
/// the setup), then `+memory` when the kernel has the controller,
/// best-effort: a missing or refused memory controller is one console line,
/// and the pids limit still applies. Returns whether the memory ceiling can
/// be written.
fn enable_exec_controllers(
    mut write: impl FnMut(&str) -> io::Result<()>,
    pids: bool,
    memory_present: bool,
) -> Result<bool, String> {
    if pids {
        write("+pids").map_err(|e| format!("enable +pids: {e}"))?;
    }
    if !memory_present {
        eprintln!(
            "proxenos-agent-entrypoint: exec memory ceiling NOT applied: the guest kernel has \
             no memory controller"
        );
        return Ok(false);
    }
    match write("+memory") {
        Ok(()) => Ok(true),
        Err(e) => {
            eprintln!(
                "proxenos-agent-entrypoint: exec memory ceiling NOT applied: enable +memory: {e}"
            );
            Ok(false)
        }
    }
}

fn cap_exec_memory(cg: &std::path::Path) -> Result<(), String> {
    let meminfo =
        std::fs::read_to_string("/proc/meminfo").map_err(|e| format!("read /proc/meminfo: {e}"))?;
    let total_kib: u64 = meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemTotal:"))
        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse().ok())
        .ok_or("no MemTotal in /proc/meminfo")?;
    let ceiling = exec_memory_ceiling(total_kib.saturating_mul(1024));
    std::fs::write(cg.join("memory.max"), ceiling.to_string())
        .map_err(|e| format!("write memory.max = {ceiling}: {e}"))
}

/// Make an exec child join [`EXEC_CGROUP`] before it execs, when a limit is
/// set. A failed join fails the spawn: once the limit applies to this guest,
/// no exec runs outside it.
fn join_exec_cgroup(cmd: &mut Command) {
    let Some(procs) = EXEC_CGROUP_PROCS.get() else {
        return;
    };
    let fd = procs.as_raw_fd();
    // SAFETY (pre_exec): runs in the forked child before exec and makes one
    // async-signal-safe `write(2)` on a descriptor PID 1 holds open for its
    // whole life (the static above is never dropped). "0" names the writer,
    // so the child migrates itself.
    unsafe {
        cmd.pre_exec(move || {
            if libc::write(fd, b"0".as_ptr().cast(), 1) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// Collect cmdline tokens whose key is `<prefix><index>` into
/// `(index, value)` pairs (unparseable indices skipped).
fn prefixed_tokens<'a>(toks: &HashMap<&'a str, &'a str>, prefix: &str) -> Vec<(u32, &'a str)> {
    toks.iter()
        .filter_map(|(k, v)| {
            k.strip_prefix(prefix)
                .and_then(|n| n.parse::<u32>().ok())
                .map(|i| (i, *v))
        })
        .collect()
}

/// Thin wrapper over `mount(2)`. `data` is the comma-separated options
/// string (e.g. `size=...` for tmpfs) or `None`.
fn mount_one(
    source: &str,
    target: &str,
    fstype: &str,
    flags: libc::c_ulong,
    data: Option<&str>,
) -> Result<(), String> {
    use std::ffi::CString;
    let c_source = CString::new(source).map_err(|e| format!("mount source {source:?}: {e}"))?;
    let c_target = CString::new(target).map_err(|e| format!("mount target {target:?}: {e}"))?;
    let c_fstype = CString::new(fstype).map_err(|e| format!("mount fstype {fstype:?}: {e}"))?;
    let c_data = data
        .map(CString::new)
        .transpose()
        .map_err(|e| format!("mount data: {e}"))?;
    let data_ptr = c_data
        .as_ref()
        .map_or(std::ptr::null(), |c| c.as_ptr() as *const libc::c_void);
    // SAFETY: all four type/path pointers are valid NUL-terminated
    // CStrings (or NULL for `data`); `mount(2)` only reads them and
    // returns -1 + errno on failure. As the guest VM's PID 1 we hold
    // CAP_SYS_ADMIN, so the mount is permitted.
    let rc = unsafe {
        libc::mount(
            c_source.as_ptr(),
            c_target.as_ptr(),
            c_fstype.as_ptr(),
            flags,
            data_ptr,
        )
    };
    if rc != 0 {
        return Err(format!(
            "mount {source:?} -> {target:?} (type {fstype}): {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

/// Parse a `proxenos.mount9p.<i>=<port>:<aname>:<guest>:<ro|rw>` token value
/// into `(port, aname, guest, ro)`. `port` (decimal, dialed at CID 2) and
/// `aname` (generated, colon-free) peel off the LEFT with `split_once`;
/// `<ro|rw>` peels off the RIGHT with `rsplit_once`, so the guest path in the
/// middle may itself contain ':' (e.g. a Windows drive letter on the 9.7
/// arm — the branch is shared). Pure — the mount side is `mount_one` above.
fn parse_mount9p_token(spec: &str) -> Result<(u32, &str, &str, bool), String> {
    let (port_str, rest) = spec
        .split_once(':')
        .ok_or_else(|| format!("malformed proxenos.mount9p token: {spec:?}"))?;
    let port: u32 = port_str
        .parse()
        .map_err(|_| format!("bad proxenos.mount9p port in token {spec:?}"))?;
    let (aname, rest) = rest
        .split_once(':')
        .ok_or_else(|| format!("malformed proxenos.mount9p token: {spec:?}"))?;
    let (guest, mode) = rest
        .rsplit_once(':')
        .ok_or_else(|| format!("malformed proxenos.mount9p token: {spec:?}"))?;
    let ro = match mode {
        "ro" => true,
        "rw" => false,
        other => {
            return Err(format!(
                "bad mount mode {other:?} in proxenos.mount9p token {spec:?}"
            ));
        }
    };
    if guest.is_empty() {
        return Err(format!(
            "empty guest path in proxenos.mount9p token: {spec:?}"
        ));
    }
    Ok((port, aname, guest, ro))
}

fn run_daemon() -> ! {
    let result = daemon_main();
    // Every return of the init — a closed control channel (a proxd crash or
    // stop), a shutdown request, an error — ends the VM, and with it the
    // guest page cache: sync any harness image first (finding F1).
    let _ = sync_harness_images();
    match result {
        Ok(()) => std::process::exit(0),
        Err(e) => {
            eprintln!("proxenos-agent-entrypoint: --daemon: {e}");
            std::process::exit(1);
        }
    }
}

/// `--egress-selftest` (v1.0/phase-12 M12.5a): prove the per-UVM egress
/// data-plane carries bytes host<->guest. Dials the daemon egress endpoint
/// directly (cid 2 / [`EGRESS_VSOCK_PORT`] on the VM path) — bypassing the
/// in-guest loopback relay so the test exercises the HvSocket/vsock listener
/// the backend installs in `create()`, not the relay — and writes a `CONNECT`
/// to a host the sandbox's `DnsAllowList` policy does NOT permit. The daemon
/// proxy refuses with `403 Forbidden` and records `network.connection_denied`
/// (the authoritative proof, asserted by the daemon e2e test). Exit 0 iff the
/// proxy denied the attempt.
fn run_egress_selftest() -> ! {
    match egress_selftest_main() {
        Ok(()) => {
            println!("egress-selftest: ok (CONNECT denied by policy as expected)");
            std::process::exit(0);
        }
        Err(e) => {
            eprintln!("proxenos-agent-entrypoint: --egress-selftest: {e}");
            std::process::exit(1);
        }
    }
}

fn egress_selftest_main() -> Result<(), String> {
    let identity = discover_identity()?;
    let mut stream = connect_egress_upstream(identity.transport)?;
    // `blocked.example` is deliberately outside the proof sandbox's allow-list.
    probe_dataplane(
        &mut stream,
        b"CONNECT blocked.example:443 HTTP/1.1\r\nHost: blocked.example:443\r\n\r\n",
        "403",
    )
}

/// `--inference-selftest` (v1.0/phase-12 M12.5a): prove the per-UVM inference
/// data-plane carries bytes host<->guest. Dials the daemon inference endpoint
/// directly (cid 2 / [`INFERENCE_VSOCK_PORT`]) and issues the free zero-pool
/// `GET /v1/models` probe (no inference, no model fault-in). The daemon
/// endpoint serves it and returns `200`. Exit 0 iff the response is `200`.
fn run_inference_selftest() -> ! {
    match inference_selftest_main() {
        Ok(()) => {
            println!("inference-selftest: ok (GET /v1/models returned 200)");
            std::process::exit(0);
        }
        Err(e) => {
            eprintln!("proxenos-agent-entrypoint: --inference-selftest: {e}");
            std::process::exit(1);
        }
    }
}

fn inference_selftest_main() -> Result<(), String> {
    let identity = discover_identity()?;
    let mut stream = connect_inference_upstream(identity.transport)?;
    probe_dataplane(
        &mut stream,
        b"GET /v1/models HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        "200",
    )
}

/// Write `request` to `stream`, read the HTTP status line, and verify its
/// status code equals `expect_code`. Shared by the two data-plane self-tests;
/// generic over the byte stream so the hermetic unit tests can drive it over a
/// TCP loopback pair.
fn probe_dataplane<S: Read + Write>(
    stream: &mut S,
    request: &[u8],
    expect_code: &str,
) -> Result<(), String> {
    stream
        .write_all(request)
        .map_err(|e| format!("write request: {e}"))?;
    stream.flush().map_err(|e| format!("flush request: {e}"))?;
    // Read until the status line (first CRLF) lands or the peer closes. A
    // bounded cap guards against a misbehaving peer that streams forever.
    let mut buf = Vec::new();
    let mut chunk = [0u8; 256];
    loop {
        let n = stream
            .read(&mut chunk)
            .map_err(|e| format!("read response: {e}"))?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(2).any(|w| w == b"\r\n") || buf.len() > 8192 {
            break;
        }
    }
    let status_line = buf
        .split(|&b| b == b'\r' || b == b'\n')
        .next()
        .unwrap_or(&[]);
    let status_line = String::from_utf8_lossy(status_line);
    // The HTTP status line is `HTTP/1.1 <code> <reason>`.
    let code = status_line.split_whitespace().nth(1).unwrap_or("");
    if code == expect_code {
        Ok(())
    } else {
        Err(format!(
            "expected HTTP status {expect_code}, got status line {status_line:?}"
        ))
    }
}

// ---------------------------------------------------------------------------
// `--egress-connect <host> <port>` — ssh's ProxyCommand (gortyn/3.2)
// ---------------------------------------------------------------------------

/// `ssh` reads any non-zero ProxyCommand exit as "the proxy failed" and
/// reports it as `proxy command exited with status N`; 255 is the value
/// `proxenos-ssh` chose (`dial::EXIT_FAILURE`), so the two ProxyCommand
/// doors read alike in ssh's own error line.
const EGRESS_CONNECT_EXIT_FAILURE: i32 = 255;

/// `--egress-connect <host> <port>` (ADR 0037 clause 4): the `ProxyCommand`
/// OpenSSH runs inside a `DnsAllowList` sandbox, named by the per-sandbox
/// `/run/proxenos/ssh_config` stanza. Dials the in-guest egress relay
/// ([`crate::EGRESS_RELAY_ADDR`]), sends `CONNECT host:port`, and on `200`
/// pumps stdio↔socket until either side closes. The daemon's proxy admits
/// or refuses the destination under the recipe's declared protocol exactly
/// as for HTTPS — this helper adds no authority and no policy; the
/// sandbox's landlock and seccomp filters are already in force (it is a
/// grandchild of the harness). Exit 0 once the tunnel was established,
/// whichever side ends it. Any failure BEFORE the tunnel — the relay
/// unreachable (a one-shot sandbox runs no relay), a non-200 reply such as
/// the proxy's `403 Forbidden`, a malformed or over-long head — is ONE
/// stderr line prefixed `proxenos-agent-entrypoint:` and exit 255; ssh
/// inherits that stderr, so the line is what the operator reads
/// (future/0096).
fn run_egress_connect(args: &[String]) -> ! {
    let outcome = match args {
        [host, port] => egress_connect_main(host, port),
        _ => Err("usage: proxenos-agent-entrypoint --egress-connect <host> <port>".to_string()),
    };
    match outcome {
        Ok(()) => std::process::exit(0),
        Err(e) => {
            eprintln!("proxenos-agent-entrypoint: {e}");
            std::process::exit(EGRESS_CONNECT_EXIT_FAILURE);
        }
    }
}

fn egress_connect_main(host: &str, port: &str) -> Result<(), String> {
    let port: u16 = port
        .parse()
        .map_err(|_| format!("--egress-connect: bad port {port:?}"))?;
    let mut relay = std::net::TcpStream::connect(crate::EGRESS_RELAY_ADDR).map_err(|e| {
        format!(
            "--egress-connect: connect egress relay {}: {e}",
            crate::EGRESS_RELAY_ADDR
        )
    })?;
    let surplus = egress_connect_handshake(&mut relay, host, port)?;
    // SAFETY: fds 0 and 1 are the stdio pipes ssh handed this process. Each
    // is wrapped exactly once, here, and `io::stdin`/`io::stdout` are never
    // used afterwards, so no other owner closes them. Raw `File`s are
    // unbuffered on purpose: `io::stdout()` is a LineWriter, which would
    // hold binary SSH packets back until a newline and deadlock the key
    // exchange.
    let stdin = unsafe { std::fs::File::from_raw_fd(0) };
    let stdout = unsafe { std::fs::File::from_raw_fd(1) };
    egress_connect_pump(relay, &surplus, stdin, stdout);
    Ok(())
}

/// Pump stdio↔`upstream` until either side closes: `surplus` first to
/// stdout, then stdin→upstream on a worker thread (half-closing the
/// socket's write side at stdin EOF so the destination sees ssh's own
/// close), and upstream→stdout on this thread. Returns when the upstream
/// closes or stdout fails — ssh gone; `EPIPE` is a normal end since Rust
/// ignores SIGPIPE — without waiting for the stdin thread: ssh wants EOF
/// on our stdout the moment the destination hangs up, and its stdin may
/// stay open past that. `relay_pump`'s shape, but over
/// [`pump_bytes`], never `io::copy`: the stdio here are the `pipe(2)`
/// ends ssh hands its ProxyCommand, and std specializes a socket→pipe
/// `io::copy` into `splice(2)`, which holds the pipe's mutex while it
/// sleeps for socket data. ssh is single-threaded and reads our stdout
/// before it writes its next packet, so its `read(2)` blocks on that
/// mutex, the destination never gets the packet it is waiting for, and
/// the two sit until sshd's LoginGraceTime — observed as a KEXINIT that
/// never crosses in either direction (gortyn/3.2 S8, the G1 rig).
/// `egress_connect_pump_never_holds_the_stdout_pipe_against_its_reader`
/// pins it over real pipes; the socketpair test cannot (sockets never
/// splice).
fn egress_connect_pump<R, W>(upstream: std::net::TcpStream, surplus: &[u8], stdin: R, mut stdout: W)
where
    R: Read + Send + 'static,
    W: Write + Send + 'static,
{
    if !surplus.is_empty() && (stdout.write_all(surplus).is_err() || stdout.flush().is_err()) {
        return;
    }
    let Ok(mut to_upstream) = upstream.try_clone() else {
        return;
    };
    std::thread::spawn(move || {
        let mut src = stdin;
        let _ = pump_bytes(&mut src, &mut to_upstream);
        let _ = to_upstream.shutdown(std::net::Shutdown::Write);
    });
    let mut src = upstream;
    let _ = pump_bytes(&mut src, &mut stdout);
    let _ = stdout.flush();
}

/// A plain read/write copy loop — `io::copy` without its Linux
/// `splice`/`sendfile` specialization (see [`egress_connect_pump`] for why
/// that specialization deadlocks a ProxyCommand). Ends at the source's
/// EOF (`Ok`) or the first non-`Interrupted` error on either side.
fn pump_bytes<R: Read + ?Sized, W: Write + ?Sized>(src: &mut R, dst: &mut W) -> io::Result<()> {
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = match src.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        dst.write_all(&buf[..n])?;
    }
}

/// SIGTERM/SIGINT handler for the PID-1 init: sync any harness image, then
/// exit. Only async-signal-safe calls are made — when init exits,
/// the kernel SIGKILLs every other process in the PID namespace, so no
/// explicit child reaping is required at shutdown. Orphans adopted while
/// serving are `crate::reaper`'s.
extern "C" fn on_termination_signal(_sig: libc::c_int) {
    // A harness image's guest page cache dies with this init (finding F1),
    // so sync it first. `sync_harness_images` reads atomics and calls
    // `syncfs(2)`, both async-signal-safe.
    let _ = sync_harness_images();
    // SAFETY: `_exit` is async-signal-safe.
    unsafe { libc::_exit(0) };
}

/// Install [`on_termination_signal`] for SIGTERM and SIGINT so the
/// container init actually stops when signalled (see `daemon_main`).
fn install_termination_handlers() {
    // Use `sigaction` (not `signal`) for a well-defined handler install
    // with no SA_RESTART surprises. SAFETY: registering an
    // async-signal-safe handler; the `sigaction` struct is zero-initialized
    // then populated with the handler address.
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on_termination_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        libc::sigemptyset(&mut sa.sa_mask);
        sa.sa_flags = 0;
        let _ = libc::sigaction(libc::SIGTERM, &sa, std::ptr::null_mut());
        let _ = libc::sigaction(libc::SIGINT, &sa, std::ptr::null_mut());
    }
}

/// Real `--daemon` body: discover identity, connect, handshake,
/// dispatch frames. Transport-agnostic over [`DaemonStream`].
fn daemon_main() -> Result<(), String> {
    // As the container's PID 1, install SIGTERM/SIGINT handlers. The
    // kernel silently DROPS un-handled signals sent to a PID-namespace
    // init (other than SIGKILL/SIGSTOP from an ancestor), so without a
    // handler the daemon's graceful wall-clock / destroy SIGTERM is a
    // no-op and only the SIGKILL escalation — after a multi-second grace
    // — actually stops us. The handler exits immediately; the kernel then
    // tears down the rest of the PID namespace. Installed before anything
    // else so a kill that races startup still lands.
    install_termination_handlers();

    let identity = discover_identity()?;

    // Start the in-sandbox loopback relays the daemon wired (egress —
    // v1.0/3.4 Linux UDS, v1.0/3.5 macOS vsock — and/or the inference pump,
    // v1.0/phase-7). Independent of the control connection below: they
    // forward to their data-plane endpoints (egress.sock / vsock 52001;
    // inference.sock / vsock 52002), never the daemon control path.
    // Long-lived (`--daemon`) sandboxes only; one-shot exec never reaches
    // here. Started after identity discovery so they know the transport —
    // and so the Linux-only cap-drop runs while still single-threaded,
    // before the control connection spawns anything.
    // future/0182: the Firecracker guest's PID 1 serves capless, as the
    // container tier's init does. The FC signal is the in-guest MAC token,
    // never an env var; AVF and HCS keep their posture (future/0011).
    #[cfg(target_arch = "x86_64")]
    let armed_guest = seccomp_allowlist_requested();
    #[cfg(not(target_arch = "x86_64"))]
    let armed_guest = false;
    let start_threads = || {
        start_relays(identity.transport, armed_guest);
        // future/0192: collect adopted orphans for the sandbox's life. Started
        // after `start_relays`, whose capability drop needs a single thread.
        crate::reaper::start();
    };
    let after_ready = mounts_after_ready(&parse_cmdline(&read_proc_cmdline()));
    if !after_ready {
        start_threads();
    }

    let mut stream = DaemonStream::connect(identity.transport)?;
    let hello = build_hello_frame(identity.sandbox_id, identity.nonce);
    say_hello(&mut stream, &hello, || {
        if after_ready {
            // Before the threads, as in `run`: a harness image's format and check
            // are children that this process waits for itself.
            mount_shares_or_exit();
            start_threads();
        }
    })?;

    // Switch to SandboxControlFrame protocol. Send EntrypointHello
    // first, then enter the dispatch loop.
    let writer = std::sync::Arc::new(std::sync::Mutex::new(
        stream
            .try_clone()
            .map_err(|e| format!("clone daemon stream: {e}"))?,
    ));
    send_control_frame(
        &writer,
        proxenos_proto::sandbox_control::SandboxControlFrame {
            body: Some(
                proxenos_proto::sandbox_control::sandbox_control_frame::Body::EntrypointHello(
                    proxenos_proto::sandbox_control::EntrypointHello {
                        entrypoint_version: env!("CARGO_PKG_VERSION").to_string(),
                        libc: "musl".to_string(),
                    },
                ),
            ),
        },
    )?;

    control_loop(&mut stream, &writer, std::path::Path::new(CLIENT_FILES_DIR))
}

/// Send the `SandboxControlHello` (a ClientFrame at tag 50) and wait for proxd's
/// `SandboxControlReady`; only then run `ready`. Anything else, or a closed
/// connection, is a rejection, and `ready` does not run.
///
/// The wait has no limit of its own: proxd holds its answer back while the shares
/// are being added, and ends the VM or closes the connection when that fails.
fn say_hello<S: Read + Write>(
    stream: &mut S,
    hello: &proxenos_proto::ipc::ClientFrame,
    ready: impl FnOnce(),
) -> Result<(), String> {
    send_framed(stream, hello)?;
    let answer: proxenos_proto::ipc::ServerFrame = recv_framed(stream)?;
    match answer.body {
        Some(proxenos_proto::ipc::server_frame::Body::SandboxControlReady(_)) => {
            ready();
            Ok(())
        }
        Some(proxenos_proto::ipc::server_frame::Body::Error(err)) => {
            Err(format!("handshake rejected: {} {}", err.code, err.message))
        }
        other => Err(format!(
            "handshake rejected: unexpected ServerFrame body: {other:?}"
        )),
    }
}

/// Where the guest keeps the SSH client plumbing a VM backend delivers
/// by [`write_ssh_client_files`]: the same directory the container tier
/// sees its control-directory bind at, so the stanza's own paths
/// (`GlobalKnownHostsFile /run/proxenos/known_hosts`, the agent socket)
/// are byte-identical on every tier. On a VM this is a tmpfs the backend
/// mounts through the `proxenos.tmpfs.<i>` prelude token. The refusal
/// notice (tag 18, gortyn/6.2; [`crate::AGENT_REFUSAL_FILENAME`]) and the
/// egress refusal notice (tag 21, `future/0214`;
/// [`crate::EGRESS_REFUSAL_FILENAME`]) land here too.
const CLIENT_FILES_DIR: &str = "/run/proxenos";

/// The main inbound loop. Sequential reads from `stream`; per-exec
/// workers handle children + outbound writes via the shared `writer`
/// mutex. PTY frames (v1.0/8.1) are serviced inline against the
/// registry — they are short non-spawning operations, and the
/// sequential loop preserves the input/resize ordering the client sent.
/// (A master write CAN block if the child stopped reading and the
/// terminal input buffer is full — e.g. a ^S-stopped foreground job —
/// stalling this loop; the same head-of-line property the daemon-side
/// control channel already has for exec output, accepted for
/// interactive-scale traffic.) Returns on `ShutdownRequest` or when the
/// peer goes away. `client_files_dir` is [`CLIENT_FILES_DIR`] in
/// production; the socketpair tests pass a tempdir.
fn control_loop(
    stream: &mut DaemonStream,
    writer: &std::sync::Arc<std::sync::Mutex<DaemonStream>>,
    client_files_dir: &std::path::Path,
) -> Result<(), String> {
    let pty_registry: PtyRegistry = std::sync::Arc::new(std::sync::Mutex::new(HashMap::new()));
    let exec_groups: ExecGroups = std::sync::Arc::new(std::sync::Mutex::new(HashMap::new()));
    loop {
        let frame: proxenos_proto::sandbox_control::SandboxControlFrame = match recv_framed(stream)
        {
            Ok(f) => f,
            Err(e) => {
                eprintln!("proxenos-agent-entrypoint: peer closed or recv error: {e}");
                return Ok(());
            }
        };
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
        match frame.body {
            Some(ScfBody::ExecRequest(req)) => {
                let writer = writer.clone();
                if req.tty {
                    // Runs inline: the registry entry must be live
                    // before the next frame dispatches (the loop's
                    // ordering IS the protocol's ordering), then the
                    // blocking half spawns its own worker.
                    handle_tty_exec_request(req, writer, pty_registry.clone());
                } else {
                    let exec_groups = exec_groups.clone();
                    let exec_id = req.exec_id;
                    let refusal = writer.clone();
                    let worker = try_spawn("exec", move || {
                        if let Err(e) = handle_exec_request(req, writer, exec_groups) {
                            eprintln!("proxenos-agent-entrypoint: exec_request error: {e}");
                        }
                    });
                    if worker.is_none() {
                        let _ = refuse_exec(&refusal, exec_id, NO_THREAD);
                    }
                }
            }
            Some(ScfBody::PtyInput(pi)) => {
                pty_write(&pty_registry, pi.exec_id, &pi.chunk);
            }
            Some(ScfBody::PtyResize(pr)) => {
                pty_resize(&pty_registry, pr.exec_id, pr.rows, pr.cols);
            }
            Some(ScfBody::PtyClose(pc)) => {
                pty_close(&pty_registry, pc.exec_id);
            }
            Some(ScfBody::SignalRequest(req)) => {
                // exec_id == 0 means "signal the entrypoint (and
                // propagate to children)": every other process in the
                // sandbox first — `kill(-1, ..)` skips PID 1 (this
                // process, on every tier) and reaches each exec's own
                // group, a finished exec's leftovers, PTY sessions and
                // anything that left its group — then this process, last,
                // because its SIGTERM/SIGINT handler exits at once. Any
                // other exec_id signals that exec's group only (the
                // daemon's per-exec wall clock,
                // owed/release-readiness/t7/05); an id with no live group
                // is ignored.
                if req.exec_id == 0 {
                    // SAFETY: kill(2) with scalar arguments only; -1 is
                    // every process this one may signal, which in the
                    // sandbox's PID namespace (or VM) is the sandbox.
                    unsafe {
                        libc::kill(-1, req.signal);
                        libc::kill(libc::getpid(), req.signal);
                    }
                } else {
                    signal_exec_group(&exec_groups, req.exec_id, req.signal);
                }
            }
            Some(ScfBody::ShutdownRequest(_)) => {
                return Ok(());
            }
            Some(ScfBody::FlushRequest(req)) => {
                // Inline, like every frame: the reply follows the sync.
                let (ok, error) = match sync_harness_images() {
                    Ok(()) => (true, String::new()),
                    Err(errno) => (false, format!("syncfs: errno {errno}")),
                };
                let reply = proxenos_proto::sandbox_control::SandboxControlFrame {
                    body: Some(ScfBody::FlushReply(
                        proxenos_proto::sandbox_control::FlushReply {
                            flush_id: req.flush_id,
                            ok,
                            error,
                        },
                    )),
                };
                if let Err(e) = send_control_frame(writer, reply) {
                    eprintln!("proxenos-agent-entrypoint: flush reply: {e}");
                }
            }
            Some(ScfBody::CredentialEnv(ce)) => {
                // H.3 of v1-prelim-housekeeping: the daemon ships
                // credential-derived env vars on the control channel
                // instead of baking them into the OCI spec / kernel
                // cmdline. Apply each entry via `setenv` so children
                // spawned through subsequent `ExecRequest` frames
                // inherit the credentials. The entrypoint
                // process and its setenv-resident bytes live inside
                // the sandbox boundary — the daemon-side scrub
                // discipline is the load-bearing protection.
                for entry in ce.entries {
                    // SAFETY: std::env::set_var is unsafe on Unix
                    // because it mutates a process-global table that
                    // is not thread-safe. The entrypoint's main loop
                    // is single-threaded with respect to env
                    // mutation; per-exec workers spawn AFTER the
                    // env is in place. The frame arrives before any
                    // ExecRequest by construction (the daemon
                    // serializes credential delivery on the same
                    // mpsc, ahead of any exec_in calls).
                    unsafe {
                        std::env::set_var(&entry.name, &entry.value);
                    }
                }
            }
            Some(ScfBody::SshClientFiles(files)) => {
                // gortyn/3.3: the VM tiers' SSH client plumbing. Arrives
                // once, at the CredentialEnv point (before any exec), so
                // the first `ssh` sees both files or neither. A failure
                // is loud and leaves the stanza absent — fail closed:
                // without the stanza `ssh` has no ProxyCommand and the
                // sandbox has no ambient network.
                if let Err(e) = write_ssh_client_files(client_files_dir, &files) {
                    eprintln!(
                        "proxenos-agent-entrypoint: SSH client plumbing NOT installed under {}: \
                         {e} — ssh has no ProxyCommand in this sandbox",
                        client_files_dir.display()
                    );
                }
            }
            Some(ScfBody::AgentRefusalNotice(notice)) => {
                // gortyn/6.2 (P6-10): the agent refusal notice, as the whole
                // content of /run/proxenos/agent-refusal. The daemon sends the
                // newest content whenever it changes; each replaces the file.
                // An empty one is a fault, not a delivery: nothing is written.
                // A failure leaves the previous notice in place — the file is
                // legibility, never a control.
                if notice.line.is_empty() {
                    eprintln!("proxenos-agent-entrypoint: empty refusal notice ignored");
                } else if let Err(e) = publish_run_file(
                    client_files_dir,
                    crate::AGENT_REFUSAL_FILENAME,
                    &notice.line,
                ) {
                    eprintln!(
                        "proxenos-agent-entrypoint: refusal notice NOT written under {}: {e}",
                        client_files_dir.display()
                    );
                }
            }
            Some(ScfBody::EgressRefusalNotice(notice)) => {
                // future/0214: the egress refusal notice, as the whole content
                // of /run/proxenos/egress-refusal — its own file, never the SSH
                // notice's. The same rules as tag 18: the newest replaces the
                // file, an empty content is a fault that writes nothing, and a
                // failure leaves the previous file (legibility, never a
                // control).
                if notice.content.is_empty() {
                    eprintln!("proxenos-agent-entrypoint: empty egress refusal notice ignored");
                } else if let Err(e) = publish_run_file(
                    client_files_dir,
                    crate::EGRESS_REFUSAL_FILENAME,
                    &notice.content,
                ) {
                    eprintln!(
                        "proxenos-agent-entrypoint: egress refusal notice NOT written under {}: {e}",
                        client_files_dir.display()
                    );
                }
            }
            other => {
                eprintln!("proxenos-agent-entrypoint: unexpected inbound frame: {other:?}");
            }
        }
    }
}

/// Install the two SSH client files under `dir` from an `SshClientFiles`
/// frame: `known_hosts` FIRST, then `ssh_config` — the normative order,
/// so a partial delivery can never yield a stanza without its trust
/// store (a stanza alone would point `GlobalKnownHostsFile` at a missing
/// file). Each file goes through [`publish_run_file`]; the first failure
/// stops the sequence. Neither file is a secret: fixed text and public
/// host keys.
fn write_ssh_client_files(
    dir: &std::path::Path,
    files: &proxenos_proto::sandbox_control::SshClientFiles,
) -> Result<(), String> {
    publish_run_file(dir, "known_hosts", &files.known_hosts)?;
    publish_run_file(dir, "ssh_config", &files.ssh_config)
}

/// The ONE writer for every file the daemon publishes into the guest's
/// `/run/proxenos` over the control channel (gortyn/6.2 P6-10): tag 17's
/// two SSH client files and tag 18's refusal notice. `name` changes to
/// exactly `bytes`, at mode 0644, or not at all:
///
/// - the bytes go first to a sibling staging name drawn fresh from
///   `getrandom(2)` — never the predictable `.{name}.{pid}` this replaced —
///   opened `O_CREAT | O_EXCL | O_NOFOLLOW`, so an entry planted ahead of
///   the writer (a file, a FIFO, a symlink to anywhere, dangling or not)
///   is never opened, followed or truncated; an `EEXIST` draws a fresh
///   name, a bounded number of times;
/// - the mode is set on the open descriptor (`fchmod`), so PID 1's umask
///   is irrelevant and no path is resolved twice;
/// - `rename(2)` replaces whatever entry holds `name`: a symlink there is
///   replaced, never followed, since rename acts on the entry itself;
/// - a failure after the staging name exists unlinks it (`unlink(2)`
///   never follows either); the previous file, if any, is left whole.
///
/// Inside a VM every guest process is root and the VM is the boundary
/// (see `bind_agent_socket`), so this is defence in depth: a planted or
/// raced name misleads only its planter, and never makes PID 1 write
/// through a link it did not create.
pub fn publish_run_file(dir: &std::path::Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    publish_run_file_via(dir, name, bytes, random_suffix)
}

/// How many fresh staging names [`publish_run_file`] draws before it gives
/// up. A collision with a random 64-bit name is a planted entry, not luck,
/// so a handful is generous.
const STAGING_ATTEMPTS: usize = 4;

/// [`publish_run_file`] with its staging-name source injected, so a test can
/// plant an entry at the exact name the writer will try first.
fn publish_run_file_via(
    dir: &std::path::Path,
    name: &str,
    bytes: &[u8],
    mut suffix: impl FnMut() -> Result<String, String>,
) -> Result<(), String> {
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
    for _ in 0..STAGING_ATTEMPTS {
        let staged = dir.join(format!(".{name}.{}", suffix()?));
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&staged)
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{name}: stage: {e}")),
        };
        let written = file
            .write_all(bytes)
            .and_then(|()| file.set_permissions(std::fs::Permissions::from_mode(0o644)));
        drop(file);
        let published = written.and_then(|()| std::fs::rename(&staged, dir.join(name)));
        if let Err(e) = published {
            let _ = std::fs::remove_file(&staged);
            return Err(format!("{name}: {e}"));
        }
        return Ok(());
    }
    Err(format!(
        "{name}: every one of {STAGING_ATTEMPTS} fresh staging names was already taken"
    ))
}

/// 64 bits from `getrandom(2)` as 16 lowercase hex digits: a staging name
/// nothing in the guest can predict. The syscall is on the in-guest seccomp
/// allow-list (`SECCOMP_ALLOWLIST`); an `EINTR` is retried.
fn random_suffix() -> Result<String, String> {
    let mut buf = [0u8; 8];
    loop {
        // SAFETY: `buf` is a live, writable 8-byte buffer for the whole
        // call, and getrandom(2) writes at most `buf.len()` bytes into it.
        let n = unsafe { libc::getrandom(buf.as_mut_ptr().cast(), buf.len(), 0) };
        if usize::try_from(n).is_ok_and(|n| n == buf.len()) {
            return Ok(buf.iter().map(|b| format!("{b:02x}")).collect());
        }
        let e = io::Error::last_os_error();
        if n < 0 && e.kind() == io::ErrorKind::Interrupted {
            continue;
        }
        return Err(format!("getrandom: {e}"));
    }
}

// ============================================================
// Identity discovery + transport selection (4.5d)
// ============================================================

#[derive(Debug)]
struct Identity {
    sandbox_id: [u8; 16],
    nonce: [u8; 32],
    transport: Transport,
}

#[derive(Debug, Clone, Copy)]
enum Transport {
    /// Bind-mounted Unix socket at `DAEMON_UDS_PATH`. Linux
    /// container backend (4.4).
    Uds,
    /// AF_VSOCK connect to `(cid, port)`. macOS AVF VM backend
    /// (4.5d).
    Vsock {
        cid: u32,
        port: u32,
        /// Whether proxd asked for [`PIECES_GREETING`]'s format on the data ports:
        /// the Firecracker backend does.
        data_pieces: bool,
    },
}

const DAEMON_UDS_PATH: &str = "/run/proxenos/daemon.sock";
/// Bind-mounted daemon egress-proxy socket (v1.0/3.4). The
/// in-sandbox relay forwards harness HTTP-proxy connections here; the
/// daemon-side proxy parses `CONNECT`, checks policy + capability, and
/// tunnels to the real destination.
const EGRESS_SOCKET_PATH: &str = "/run/proxenos/egress.sock";
/// AVF host-side default CID. The host (macOS daemon) listens
/// here per `crates/proxenos-sandbox/src/backend/native_macos_vm.rs`.
const DAEMON_VSOCK_CID: u32 = 2;
/// Normative invariant: the per-VM control vsock listener is on
/// port 52000. Mirrors `NativeMacOsVmBackend::CONTROL_VSOCK_PORT`.
const DAEMON_VSOCK_PORT: u32 = 52000;
/// Per-VM egress vsock listener port (v1.0/3.5). The macOS AVF guest's
/// egress relay dials this to tunnel a harness `CONNECT` to the daemon
/// egress proxy. Mirrors `NativeMacOsVmBackend::EGRESS_VSOCK_PORT`.
const EGRESS_VSOCK_PORT: u32 = 52001;
/// Bind-mounted daemon inference-channel socket (v1.0/phase-7). The
/// in-sandbox inference pump forwards harness HTTP connections here; the
/// daemon-side endpoint routes, rewrites the model, and forwards to the
/// selected backend. Surfaces via the same `/run/proxenos` control-dir
/// bind as `daemon.sock`/`egress.sock`.
const INFERENCE_SOCKET_PATH: &str = "/run/proxenos/inference.sock";
/// Per-VM inference vsock listener port (v1.0/phase-7) — the third
/// per-VM port after control + egress. Mirrors
/// `NativeMacOsVmBackend::INFERENCE_VSOCK_PORT`
/// (`proxenos_sandbox::inference::INFERENCE_PORT`).
const INFERENCE_VSOCK_PORT: u32 = 52002;
/// Per-VM SSH-agent vsock listener port (gortyn/3.3) — the fourth per-VM
/// port after control + egress + inference, and ONE number on both VM
/// tiers: AVF leaves 52003–52006 unallocated (the Firecracker 9p share
/// plane's numbers) so the guest ABI stays constants-only, no port on the
/// wire. The in-guest agent relay dials this once per accepted
/// `SSH_AUTH_SOCK` client. Mirrors `proxenos_sandbox::agent::AGENT_PORT`
/// (the daemon-side half of the same constant).
const AGENT_VSOCK_PORT: u32 = 52007;
/// Opens a connection to a Firecracker data port (egress, inference, agent).
/// Firecracker passes a one-sided vsock shutdown on to nobody, so there the guest
/// sends a client's end as data (owed/release-readiness/t13/218): what goes to
/// proxd travels in pieces, each a 2-byte big-endian length and that many bytes.
/// The first piece is this text, an empty piece is the end. What comes back is
/// plain. proxd asks for it with `proxenos.data_pieces=1`; a change of the format
/// changes that number and this text on both sides (`proxenos_sandbox`'s
/// `pieces.rs`).
const PIECES_GREETING: &[u8] = b"proxenos-pieces/1";
/// The most bytes in one piece; proxd refuses a longer one.
const MAX_PIECE: usize = 16 * 1024;

fn discover_identity() -> Result<Identity, String> {
    let cmdline = read_proc_cmdline();
    let toks = parse_cmdline(&cmdline);
    match toks.get("proxenos.transport").copied() {
        Some(t) if VM_TRANSPORTS.contains(&t) => identity_from_cmdline(&toks),
        Some(other) => Err(format!(
            "unsupported proxenos.transport={other:?}; only \"vsock\", \"hvsock\", or unset is accepted"
        )),
        None => identity_from_env(),
    }
}

fn identity_from_cmdline(toks: &HashMap<&str, &str>) -> Result<Identity, String> {
    let sid = toks.get("proxenos.sandbox_id").copied().ok_or_else(|| {
        "proxenos.sandbox_id missing from /proc/cmdline (required on the VM path: \
         proxenos.transport=vsock|hvsock)"
            .to_string()
    })?;
    let nonce = toks.get("proxenos.nonce").copied().ok_or_else(|| {
        "proxenos.nonce missing from /proc/cmdline (required on the VM path: \
         proxenos.transport=vsock|hvsock)"
            .to_string()
    })?;
    let data_pieces = match toks.get("proxenos.data_pieces").copied() {
        None => false,
        Some("1") => true,
        Some(other) => {
            return Err(format!(
                "unsupported proxenos.data_pieces={other:?}: this guest image and its proxd are \
                 not of the same build"
            ));
        }
    };
    Ok(Identity {
        sandbox_id: parse_sandbox_id(sid)?,
        nonce: parse_nonce_hex(nonce)?,
        transport: Transport::Vsock {
            cid: DAEMON_VSOCK_CID,
            port: DAEMON_VSOCK_PORT,
            data_pieces,
        },
    })
}

fn identity_from_env() -> Result<Identity, String> {
    let sid = std::env::var("PROXENOS_SANDBOX_ID").map_err(|_| {
        "neither /proc/cmdline (proxenos.transport=vsock) nor PROXENOS_SANDBOX_ID env var \
         provided sandbox identity"
            .to_string()
    })?;
    let nonce = std::env::var("PROXENOS_SANDBOX_NONCE").map_err(|_| {
        "PROXENOS_SANDBOX_NONCE env var not set (paired with PROXENOS_SANDBOX_ID)".to_string()
    })?;
    Ok(Identity {
        sandbox_id: parse_sandbox_id(&sid)?,
        nonce: parse_nonce_hex(&nonce)?,
        transport: Transport::Uds,
    })
}

fn read_proc_cmdline() -> String {
    std::fs::read_to_string("/proc/cmdline").unwrap_or_default()
}

/// Parse a kernel command line into key/value pairs.
///
/// Tokens are whitespace-separated. Each token is split on its
/// first `=`; a token with no `=` yields an empty value.
///
/// Repeated keys resolve by NAMESPACE (R24, repo-correctness hardening):
///
/// - **`proxenos.*` keys: FIRST write wins.** Every legitimate `proxenos.*`
///   token is emitted by the backend BEFORE the attacker-influenceable
///   `proxenos.env.<i>` carry, so a forged duplicate appended later loses.
///   This is defence in DEPTH, not the fix: the fix is host-side, refusing a
///   literal that could forge a token at all (`validate_cmdline_env_literal`).
///   It has to be, because this cannot defend `init=` — the kernel consumes
///   that before the entrypoint exists.
/// - **every other key: last write wins**, matching the kernel's own
///   boolean-flag override semantics for the tokens the kernel itself reads.
fn parse_cmdline(s: &str) -> HashMap<&str, &str> {
    let mut out: HashMap<&str, &str> = HashMap::new();
    for tok in s.split_whitespace() {
        let mut split = tok.splitn(2, '=');
        let Some(k) = split.next() else { continue };
        let v = split.next().unwrap_or("");
        if k.starts_with("proxenos.") {
            out.entry(k).or_insert(v);
        } else {
            out.insert(k, v);
        }
    }
    out
}

/// `proxenos.transport` values that select the kernel-cmdline VM identity
/// path: macOS AVF `vsock` and Windows HCS `hvsock`. Both dial `AF_VSOCK` to
/// host CID 2 port 52000 — `hv_sock` presents the same `AF_VSOCK` ABI as the
/// virtio transport — so identity discovery (`identity_from_cmdline`) and every
/// cmdline-token gate (env / mounts / no-argv `--daemon` default) treat them
/// identically; only the token string differs (the daemon's
/// `NativeWindowsVmBackend` emits `hvsock`, the AVF backend emits `vsock`).
const VM_TRANSPORTS: [&str; 2] = ["vsock", "hvsock"];

/// Whether `/proc/cmdline` puts us on a kernel-cmdline VM path (vsock or
/// hvsock) — i.e. identity, env, and mounts ride cmdline tokens rather than the
/// Linux-container env/UDS path.
fn is_vm_transport(toks: &HashMap<&str, &str>) -> bool {
    toks.get("proxenos.transport")
        .is_some_and(|t| VM_TRANSPORTS.contains(t))
}

/// Whether the mounts wait for proxd's answer to the hello (owed
/// release-readiness/t6/03): the HCS backend writes `proxenos.mounts=after-ready`
/// when the sandbox has shared folders. Windows adds a share, with the user's
/// rights, only to a VM that runs, so at boot none is there yet, and proxd answers
/// once all are.
///
/// On `hvsock` alone: a Firecracker guest has to mount before its landlock and
/// seccomp, which forbid it.
fn mounts_after_ready(toks: &HashMap<&str, &str>) -> bool {
    toks.get("proxenos.transport") == Some(&"hvsock")
        && toks.get("proxenos.mounts") == Some(&"after-ready")
}

/// Whether `/proc/cmdline` carries `proxenos.seccomp=allowlist` — the
/// Firecracker backend's signal (byzantion/8.2) to arm the in-guest MAC
/// stack: `no_new_privs` + the landlock ruleset + the seccomp allow-list.
/// Only the Firecracker backend emits it (the AVF/HCS backends never do),
/// so this returns false on every other path, leaving their posture intact.
/// x86_64-only: the seccomp applier this gates is an x86_64 syscall table
/// (the aarch64 AVF-guest build never emits the token).
#[cfg(target_arch = "x86_64")]
fn seccomp_allowlist_requested() -> bool {
    let cmdline = read_proc_cmdline();
    matches!(
        parse_cmdline(&cmdline).get("proxenos.seccomp"),
        Some(&"allowlist")
    )
}

// ============================================================
// Transport abstraction (4.5d)
// ============================================================

/// Post-handshake byte stream between the entrypoint and the
/// daemon. Constructed by [`DaemonStream::connect`] based on the
/// discovered [`Transport`]; thereafter exposed only via
/// [`Read`] + [`Write`] so the rest of the entrypoint is
/// transport-agnostic.
enum DaemonStream {
    /// Bind-mounted Unix socket (Linux container backend).
    Unix(UnixStream),
    /// AF_VSOCK SOCK_STREAM fd wrapped in [`std::fs::File`]
    /// (macOS AVF VM backend). `File` is just the most convenient
    /// owning fd wrapper that already implements `Read`/`Write`
    /// over the raw read(2)/write(2) syscalls; nothing about the
    /// underlying fd is filesystem-related.
    Vsock(std::fs::File),
    /// The same on a Firecracker data port: reads are plain, and each write goes
    /// out as one piece (see [`PIECES_GREETING`]).
    Pieces(std::fs::File),
}

/// Send one piece, its length and its bytes in one write: two would cross the
/// vsock as two packets.
fn send_piece(mut vsock: &std::fs::File, bytes: &[u8]) -> io::Result<()> {
    let mut piece = Vec::with_capacity(2 + bytes.len());
    piece.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    piece.extend_from_slice(bytes);
    vsock.write_all(&piece)
}

impl DaemonStream {
    fn connect(transport: Transport) -> Result<Self, String> {
        match transport {
            Transport::Uds => {
                let s = UnixStream::connect(DAEMON_UDS_PATH)
                    .map_err(|e| format!("connect {DAEMON_UDS_PATH}: {e}"))?;
                Ok(Self::Unix(s))
            }
            Transport::Vsock { cid, port, .. } => Ok(Self::Vsock(connect_vsock(cid, port)?)),
        }
    }

    /// A connection to one of the data ports, in the format proxd asked for.
    fn connect_data_port(cid: u32, port: u32, data_pieces: bool) -> Result<Self, String> {
        let vsock = connect_vsock(cid, port)?;
        if data_pieces {
            Self::pieces(vsock).map_err(|e| format!("greet port {port}: {e}"))
        } else {
            Ok(Self::Vsock(vsock))
        }
    }

    fn pieces(vsock: std::fs::File) -> io::Result<Self> {
        send_piece(&vsock, PIECES_GREETING)?;
        Ok(Self::Pieces(vsock))
    }

    fn try_clone(&self) -> Result<Self, String> {
        match self {
            Self::Unix(s) => s
                .try_clone()
                .map(Self::Unix)
                .map_err(|e| format!("try_clone uds: {e}")),
            Self::Vsock(f) => f
                .try_clone()
                .map(Self::Vsock)
                .map_err(|e| format!("try_clone vsock: {e}")),
            Self::Pieces(f) => f
                .try_clone()
                .map(Self::Pieces)
                .map_err(|e| format!("try_clone vsock: {e}")),
        }
    }

    /// Half-close the write direction so the peer sees EOF. Used by the
    /// egress relay (v1.0/3.5) after copying one direction. `UnixStream`
    /// has a native half-close; the vsock `File` needs `shutdown(2)`
    /// directly since `std::fs::File` exposes none. On a Firecracker data port
    /// only the empty piece reaches proxd; no write may follow it.
    fn shutdown_write(&self) -> io::Result<()> {
        match self {
            Self::Unix(s) => s.shutdown(std::net::Shutdown::Write),
            Self::Pieces(f) => send_piece(f, &[]),
            Self::Vsock(f) => {
                // SAFETY: `f` owns a valid open vsock fd; `shutdown(2)`
                // takes no pointers and does not transfer ownership.
                let rc = unsafe { libc::shutdown(f.as_raw_fd(), libc::SHUT_WR) };
                if rc < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            }
        }
    }
}

impl Read for DaemonStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Unix(s) => s.read(buf),
            Self::Vsock(f) | Self::Pieces(f) => f.read(buf),
        }
    }
}

impl Write for DaemonStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Unix(s) => s.write(buf),
            Self::Vsock(f) => f.write(buf),
            // An empty piece is the end, so an empty write sends nothing.
            Self::Pieces(_) if buf.is_empty() => Ok(0),
            Self::Pieces(f) => {
                let bytes = &buf[..buf.len().min(MAX_PIECE)];
                send_piece(f, bytes).map(|()| bytes.len())
            }
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Unix(s) => s.flush(),
            Self::Vsock(f) | Self::Pieces(f) => f.flush(),
        }
    }
}

/// Open an `AF_VSOCK` `SOCK_STREAM` socket and connect to
/// `(cid, port)`. Returns an owning [`std::fs::File`] so the fd
/// is closed on drop without us having to manage it manually.
///
/// Uses raw libc to avoid adding a vsock-specific dep — the
/// entrypoint must remain static-pie musl with no dynamic
/// linker requirement.
fn connect_vsock(cid: u32, port: u32) -> Result<std::fs::File, String> {
    // Linux AF_VSOCK family. Hardcoded so the entrypoint compiles
    // cleanly regardless of whether the workspace `libc` version
    // exports the constant.
    const AF_VSOCK: libc::c_int = 40;

    // CLOEXEC: an exec's child that inherited it would keep the connection open
    // after the relay's close, and proxd would never see that close.
    // SAFETY: socket(2) is a no-pointer-arg syscall returning a
    // non-negative fd or -1 on error.
    let fd = unsafe { libc::socket(AF_VSOCK, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(format!("socket(AF_VSOCK): {}", io::Error::last_os_error()));
    }

    // Layout matches `struct sockaddr_vm` from Linux's
    // `uapi/linux/vm_sockets.h`:
    //   __kernel_sa_family_t svm_family;   // u16
    //   unsigned short        svm_reserved1; // u16
    //   __u32                 svm_port;
    //   __u32                 svm_cid;
    //   unsigned char         svm_zero[4];
    // Total 16 bytes; matches sizeof(sockaddr_vm).
    #[repr(C)]
    struct SockaddrVm {
        svm_family: libc::sa_family_t,
        svm_reserved1: u16,
        svm_port: u32,
        svm_cid: u32,
        svm_zero: [u8; 4],
    }
    let addr = SockaddrVm {
        svm_family: AF_VSOCK as libc::sa_family_t,
        svm_reserved1: 0,
        svm_port: port,
        svm_cid: cid,
        svm_zero: [0; 4],
    };

    // SAFETY: connect(2) reads (sockaddr*, socklen_t) bytes from
    // its address argument. We pass a properly-aligned,
    // fully-initialized SockaddrVm and its size in bytes.
    let rc = unsafe {
        libc::connect(
            fd,
            &addr as *const SockaddrVm as *const libc::sockaddr,
            std::mem::size_of::<SockaddrVm>() as libc::socklen_t,
        )
    };
    if rc < 0 {
        let err = io::Error::last_os_error();
        // SAFETY: closing an fd we just successfully opened. No
        // aliasing concerns; the fd has not been transferred yet.
        unsafe {
            libc::close(fd);
        }
        return Err(format!("connect vsock cid={cid} port={port}: {err}"));
    }
    // SAFETY: fd is freshly opened and not held elsewhere; we
    // transfer ownership to File. File::drop closes it.
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

// ============================================================
// Existing handshake / exec_in plumbing (unchanged from 4.4c)
// except for transport generalization via DaemonStream.
// ============================================================

fn parse_sandbox_id(s: &str) -> Result<[u8; 16], String> {
    // SandboxId Display impl is the UUID string form. Parse hex
    // groups separated by dashes.
    let raw: String = s.chars().filter(|c| *c != '-').collect();
    if raw.len() != 32 {
        return Err(format!(
            "sandbox id expected 32 hex chars (no dashes), got {}",
            raw.len()
        ));
    }
    let mut out = [0u8; 16];
    for i in 0..16 {
        let pair = &raw[i * 2..i * 2 + 2];
        out[i] = u8::from_str_radix(pair, 16).map_err(|e| format!("hex parse: {e}"))?;
    }
    Ok(out)
}

fn parse_nonce_hex(s: &str) -> Result<[u8; 32], String> {
    if s.len() != 64 {
        return Err(format!("nonce expected 64 hex chars, got {}", s.len()));
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        let pair = &s[i * 2..i * 2 + 2];
        out[i] = u8::from_str_radix(pair, 16).map_err(|e| format!("hex parse: {e}"))?;
    }
    Ok(out)
}

fn build_hello_frame(
    sandbox_id_bytes: [u8; 16],
    nonce_bytes: [u8; 32],
) -> proxenos_proto::ipc::ClientFrame {
    proxenos_proto::ipc::ClientFrame {
        request_id: 1,
        body: Some(
            proxenos_proto::ipc::client_frame::Body::SandboxControlHello(
                proxenos_proto::ipc::SandboxControlHello {
                    sandbox_id_bytes: sandbox_id_bytes.to_vec(),
                    nonce: nonce_bytes.to_vec(),
                },
            ),
        ),
    }
}

/// Length-prefixed prost write: 4-byte big-endian length + bytes.
/// Matches the framing the daemon's `Connection` uses.
fn send_framed<W: Write, M: prost::Message>(w: &mut W, msg: &M) -> Result<(), String> {
    let len = msg.encoded_len();
    if len > u32::MAX as usize {
        return Err(format!("frame too large: {len} bytes"));
    }
    let mut buf = Vec::with_capacity(len);
    msg.encode(&mut buf).map_err(|e| format!("encode: {e}"))?;
    let len_be = (len as u32).to_be_bytes();
    w.write_all(&len_be)
        .map_err(|e| format!("write length: {e}"))?;
    w.write_all(&buf).map_err(|e| format!("write body: {e}"))?;
    w.flush().map_err(|e| format!("flush: {e}"))?;
    Ok(())
}

fn recv_framed<R: Read, M: prost::Message + Default>(r: &mut R) -> Result<M, String> {
    let mut len_buf = [0u8; 4];
    r.read_exact(&mut len_buf)
        .map_err(|e| format!("read length: {e}"))?;
    let len = u32::from_be_bytes(len_buf) as usize;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)
        .map_err(|e| format!("read body: {e}"))?;
    M::decode(&buf[..]).map_err(|e| format!("decode: {e}"))
}

fn send_control_frame(
    writer: &std::sync::Arc<std::sync::Mutex<DaemonStream>>,
    frame: proxenos_proto::sandbox_control::SandboxControlFrame,
) -> Result<(), String> {
    let mut guard = writer
        .lock()
        .map_err(|_| "writer mutex poisoned".to_string())?;
    send_framed(&mut *guard, &frame)
}

/// Live pipe-mode execs, keyed by exec_id, to their process group: each
/// exec child leads its own group (its pid), so a per-exec signal reaches
/// the child's whole tree (an `npm install`'s scripts, a shell's
/// backgrounded job) and nothing else. An entry lives from the spawn
/// until the exec's output pipes close — the condition its exit frame
/// waits on — so a group member still holding them after the leader
/// exits is reachable too. The leader is reaped at its exit as before;
/// the kernel keeps the group's number allocated while any member lives,
/// so the entry can name another group only if every member is gone
/// while a process outside the group still holds the pipes AND the pid
/// space wraps in that window — a misdirected signal inside the same
/// sandbox. A process that left the group (`setsid`) is out of the
/// per-exec signal's reach; the sandbox-wide one reaches it.
type ExecGroups = std::sync::Arc<std::sync::Mutex<HashMap<i64, libc::pid_t>>>;

fn lock_exec_groups(groups: &ExecGroups) -> std::sync::MutexGuard<'_, HashMap<i64, libc::pid_t>> {
    // Every critical section is one map step, so poison is ignored.
    groups.lock().unwrap_or_else(|p| p.into_inner())
}

/// An exec's `ExecGroups` entry, removed when this drops — on every exit
/// path of `handle_exec_request`, a panic's unwind included, so no entry
/// outlives its exec.
struct ExecGroupEntry<'a> {
    groups: &'a ExecGroups,
    exec_id: i64,
}

impl<'a> ExecGroupEntry<'a> {
    fn insert(groups: &'a ExecGroups, exec_id: i64, pgid: libc::pid_t) -> Self {
        lock_exec_groups(groups).insert(exec_id, pgid);
        Self { groups, exec_id }
    }
}

impl Drop for ExecGroupEntry<'_> {
    fn drop(&mut self) {
        lock_exec_groups(self.groups).remove(&self.exec_id);
    }
}

fn signal_exec_group(groups: &ExecGroups, exec_id: i64, signal: i32) {
    let groups = lock_exec_groups(groups);
    if let Some(&pgid) = groups.get(&exec_id) {
        // SAFETY: kill(2) with a negative pid signals that process group;
        // scalar arguments only. See `ExecGroups` for why the group is
        // this exec's.
        unsafe {
            libc::kill(-pgid, signal);
        }
    }
}

const NO_THREAD: &str = "the sandbox has no free thread for this exec";

/// Report an exec that could not run: `why` on its stderr, then the -1 exit
/// sentinel.
fn refuse_exec(
    writer: &std::sync::Arc<std::sync::Mutex<DaemonStream>>,
    exec_id: i64,
    why: &str,
) -> Result<(), String> {
    let _ = send_control_frame(
        writer,
        proxenos_proto::sandbox_control::SandboxControlFrame {
            body: Some(
                proxenos_proto::sandbox_control::sandbox_control_frame::Body::ExecOutput(
                    proxenos_proto::sandbox_control::ExecOutput {
                        exec_id,
                        stream: proxenos_proto::sandbox_control::exec_output::Stream::Stderr as i32,
                        chunk: format!("{why}\n").into_bytes(),
                    },
                ),
            ),
        },
    );
    send_exit(writer, exec_id, -1, 0)
}

fn handle_exec_request(
    req: proxenos_proto::sandbox_control::ExecRequest,
    writer: std::sync::Arc<std::sync::Mutex<DaemonStream>>,
    exec_groups: ExecGroups,
) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    if req.argv.is_empty() {
        return send_exit(&writer, req.exec_id, -1, 0);
    }

    let mut cmd = Command::new(&req.argv[0]);
    cmd.args(&req.argv[1..]);
    cmd.envs(parse_kv_env(&req.env));
    if !req.working_dir.is_empty() {
        cmd.current_dir(&req.working_dir);
    }
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    // Its own process group, so a per-exec signal reaches its tree only.
    cmd.process_group(0);
    join_exec_cgroup(&mut cmd);

    // The claim keeps the reaper off this child's status until `wait`.
    let (mut child, claim) = match crate::reaper::spawn_owned(&mut cmd) {
        Ok(c) => c,
        Err(e) => {
            // A spawn failure MUST still produce a report: the daemon
            // awaits this exec's exit frame, so bailing without one
            // would hang the exec (and a recipe launch waiting on its
            // setup command) until the daemon-side wall clock — or
            // forever. Surface the OS error as a stderr chunk + the
            // -1 exit sentinel instead.
            let msg = format!("spawn {}: {e}", req.argv[0]);
            return refuse_exec(&writer, req.exec_id, &msg);
        }
    };
    // Declared after `claim`, so an unwind drops the entry first.
    let group_entry = ExecGroupEntry::insert(&exec_groups, req.exec_id, child.id() as libc::pid_t);
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    // Two reader threads forward stdout/stderr chunks back to the
    // daemon. They exit on EOF.
    let exec_id = req.exec_id;
    let stdout_writer = writer.clone();
    let stdout_handle = try_spawn("exec stdout", move || {
        if let Some(s) = stdout {
            forward_pipe(
                s,
                exec_id,
                proxenos_proto::sandbox_control::exec_output::Stream::Stdout,
                stdout_writer,
            );
        }
    });
    let stderr_writer = writer.clone();
    let stderr_handle = try_spawn("exec stderr", move || {
        if let Some(s) = stderr {
            forward_pipe(
                s,
                exec_id,
                proxenos_proto::sandbox_control::exec_output::Stream::Stderr,
                stderr_writer,
            );
        }
    });

    // Its output would be lost, so the exec is refused and its tree killed.
    let refused = stdout_handle.is_none() || stderr_handle.is_none();
    if refused {
        signal_exec_group(&exec_groups, exec_id, libc::SIGKILL);
    }
    let waited = child.wait();
    drop(claim);
    for reader in [stdout_handle, stderr_handle].into_iter().flatten() {
        let _ = reader.join();
    }
    // Only now, with the pipes closed (see `ExecGroups`); the wait's error
    // path included.
    drop(group_entry);
    if refused {
        return refuse_exec(&writer, exec_id, NO_THREAD);
    }
    let status = waited.map_err(|e| format!("wait: {e}"))?;

    let (exit_code, signal) = match status.code() {
        Some(c) => (c, 0),
        None => {
            use std::os::unix::process::ExitStatusExt;
            (-1, status.signal().unwrap_or(0))
        }
    };
    send_exit(&writer, exec_id, exit_code, signal)
}

fn parse_kv_env(env: &[String]) -> Vec<(String, String)> {
    env.iter()
        .filter_map(|s| {
            let mut split = s.splitn(2, '=');
            Some((split.next()?.to_string(), split.next()?.to_string()))
        })
        .collect()
}

fn forward_pipe<R: Read>(
    mut r: R,
    exec_id: i64,
    stream: proxenos_proto::sandbox_control::exec_output::Stream,
    writer: std::sync::Arc<std::sync::Mutex<DaemonStream>>,
) {
    let mut buf = [0u8; 4096];
    loop {
        match r.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => {
                let frame = proxenos_proto::sandbox_control::SandboxControlFrame {
                    body: Some(
                        proxenos_proto::sandbox_control::sandbox_control_frame::Body::ExecOutput(
                            proxenos_proto::sandbox_control::ExecOutput {
                                exec_id,
                                stream: stream as i32,
                                chunk: buf[..n].to_vec(),
                            },
                        ),
                    ),
                };
                if send_control_frame(&writer, frame).is_err() {
                    return;
                }
            }
            Err(_) => return,
        }
    }
}

fn send_exit(
    writer: &std::sync::Arc<std::sync::Mutex<DaemonStream>>,
    exec_id: i64,
    exit_code: i32,
    signal: i32,
) -> Result<(), String> {
    // Every exec end passes here: sync any harness image BEFORE the daemon
    // learns the exec ended, so what it wrote survives a stop that follows
    // (the operator's window-shrink ruling, B3, 2026-10-20). A no-op without
    // an image.
    if let Err(errno) = sync_harness_images() {
        eprintln!(
            "proxenos-agent-entrypoint: harness image sync after exec {exec_id}: errno {errno}"
        );
    }
    let frame = proxenos_proto::sandbox_control::SandboxControlFrame {
        body: Some(
            proxenos_proto::sandbox_control::sandbox_control_frame::Body::ExitFrame(
                proxenos_proto::sandbox_control::ExitFrame {
                    exec_id,
                    exit_code,
                    signal,
                },
            ),
        ),
    };
    send_control_frame(writer, frame)
}

// ============================================================
// PTY exec mode (v1.0/8.1)
// ============================================================

/// Live PTY sessions, keyed by exec_id. The inbound control loop
/// services `PtyInput`/`PtyResize`/`PtyClose` against this table;
/// the per-exec worker inserts its entry at spawn and removes it
/// after the child is reaped (idempotently — a `PtyClose` may have
/// removed it first).
type PtyRegistry = std::sync::Arc<std::sync::Mutex<HashMap<i64, PtyEntry>>>;

/// Master-side handles for one live PTY exec.
struct PtyEntry {
    /// Dup of the PTY master: `PtyInput` writes and `PtyResize`
    /// ioctls land here.
    master: std::fs::File,
    /// Write end of the reader thread's wake-up pipe. Dropping the
    /// entry closes it; the reader observes POLLHUP on the read end,
    /// exits, and thereby drops the LAST master descriptor — which
    /// is what actually hangs the terminal up (SIGHUP to the child's
    /// session). Held, never written.
    _shutdown_wr: std::fs::File,
}

/// `TIOCSPTLCK`/`TIOCGPTN` hardcoded like `AF_VSOCK` above: stable
/// kernel ABI values, so the entrypoint compiles cleanly regardless
/// of whether the workspace `libc` version exports the constants.
const TIOCSPTLCK: libc::c_ulong = 0x4004_5431;
const TIOCGPTN: libc::c_ulong = 0x8004_5430;

/// Open a pseudo-terminal pair via `/dev/ptmx` (the ioctl spelling
/// of `openpty(3)`, hand-rolled to stay independent of libc-version
/// helper coverage — the `SockaddrVm`/`capset` precedent). Applies
/// `init_rows`/`init_cols` to the new terminal when both are
/// nonzero; `0` leaves the kernel default (0×0) for the client's
/// first resize to fill in.
fn open_pty_pair(init_rows: u32, init_cols: u32) -> Result<(std::fs::File, std::fs::File), String> {
    // SAFETY: open(2) with a valid NUL-terminated path and no other
    // pointer arguments; returns an fd or -1.
    let master_fd = unsafe {
        libc::open(
            c"/dev/ptmx".as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC,
        )
    };
    if master_fd < 0 {
        return Err(format!("open /dev/ptmx: {}", io::Error::last_os_error()));
    }
    // SAFETY: master_fd is freshly opened and not held elsewhere;
    // File::drop closes it on every subsequent error path.
    let master = unsafe { std::fs::File::from_raw_fd(master_fd) };

    let unlock: libc::c_int = 0;
    // SAFETY: TIOCSPTLCK reads a c_int (0 = unlock the slave) from
    // the pointer; master_fd is a valid ptmx fd owned by `master`.
    if unsafe { libc::ioctl(master_fd, TIOCSPTLCK as _, &unlock) } < 0 {
        return Err(format!("ioctl TIOCSPTLCK: {}", io::Error::last_os_error()));
    }
    let mut pts_num: libc::c_int = 0;
    // SAFETY: TIOCGPTN writes the slave index into the c_int at the
    // pointer.
    if unsafe { libc::ioctl(master_fd, TIOCGPTN as _, &mut pts_num) } < 0 {
        return Err(format!("ioctl TIOCGPTN: {}", io::Error::last_os_error()));
    }

    let slave_path = format!("/dev/pts/{pts_num}");
    let slave = {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            // O_NOCTTY: the slave must not become the ENTRYPOINT's
            // controlling terminal — only the child adopts it, via
            // TIOCSCTTY after setsid in pre_exec.
            .custom_flags(libc::O_NOCTTY)
            .open(&slave_path)
            .map_err(|e| format!("open {slave_path}: {e}"))?
    };

    if init_rows > 0 && init_cols > 0 {
        set_winsize(
            master_fd,
            init_rows.min(u16::MAX as u32) as u16,
            init_cols.min(u16::MAX as u32) as u16,
        )
        .map_err(|e| format!("ioctl TIOCSWINSZ: {e}"))?;
    }
    Ok((master, slave))
}

/// Apply `TIOCSWINSZ` to a PTY fd (master and slave name the same
/// terminal; we always pass the master). The kernel raises SIGWINCH
/// in the foreground process group as a side effect.
fn set_winsize(fd: libc::c_int, rows: u16, cols: u16) -> io::Result<()> {
    let ws = libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: TIOCSWINSZ reads a `struct winsize` from the pointer;
    // `ws` is fully initialized and lives for the call.
    if unsafe { libc::ioctl(fd, libc::TIOCSWINSZ as _, &ws) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Send one `PtyOutput` frame for `exec_id` through the shared
/// writer (the [`forward_pipe`] analogue for terminal output).
fn send_pty_output(
    writer: &std::sync::Arc<std::sync::Mutex<DaemonStream>>,
    exec_id: i64,
    chunk: Vec<u8>,
) -> Result<(), String> {
    send_control_frame(
        writer,
        proxenos_proto::sandbox_control::SandboxControlFrame {
            body: Some(
                proxenos_proto::sandbox_control::sandbox_control_frame::Body::PtyOutput(
                    proxenos_proto::sandbox_control::PtyOutput { exec_id, chunk },
                ),
            ),
        },
    )
}

/// `tty = true` sibling of [`handle_exec_request`] — the SYNCHRONOUS
/// half, run ON the control loop. The control channel is ordered and
/// a client may legitimately write terminal input immediately after
/// the exec request (type-ahead), so the PTY registry entry MUST
/// exist before the loop dispatches any later frame: registering from
/// the worker thread after spawn dropped exactly that input on the
/// floor (live-found at the 8.1 AVF validation under workspace-run
/// timing; pinned by `tty_input_sent_before_spawn_is_buffered`).
/// Opens the PTY pair (the open slave makes early input echo + buffer
/// in the line discipline even before the child exists), creates the
/// reader wake-up pipe, registers the entry, and hands the blocking
/// half ([`run_tty_exec`]) to a worker thread. Setup failures report
/// a PtyOutput chunk + the -1 exit frame, like the pipe path.
fn handle_tty_exec_request(
    req: proxenos_proto::sandbox_control::ExecRequest,
    writer: std::sync::Arc<std::sync::Mutex<DaemonStream>>,
    registry: PtyRegistry,
) {
    let exec_id = req.exec_id;
    if req.argv.is_empty() {
        let _ = send_exit(&writer, exec_id, -1, 0);
        return;
    }

    let (master, slave) = match open_pty_pair(req.init_rows, req.init_cols) {
        Ok(pair) => pair,
        Err(e) => {
            // Like the pipe path's spawn failure: the daemon awaits
            // this exec's exit frame, so report rather than bail.
            let _ = send_pty_output(&writer, exec_id, format!("openpty: {e}\r\n").into_bytes());
            let _ = send_exit(&writer, exec_id, -1, 0);
            return;
        }
    };

    // Reader wake-up pipe; see PtyEntry::_shutdown_wr.
    let mut pipefds = [0 as libc::c_int; 2];
    // SAFETY: pipe2 writes two fds into the 2-element array.
    if unsafe { libc::pipe2(pipefds.as_mut_ptr(), libc::O_CLOEXEC) } < 0 {
        let _ = send_pty_output(&writer, exec_id, b"pipe2 failed\r\n".to_vec());
        let _ = send_exit(&writer, exec_id, -1, 0);
        return;
    }
    // SAFETY: both fds are freshly created and owned by these two
    // Files exclusively from here on.
    let shutdown_rd = unsafe { std::fs::File::from_raw_fd(pipefds[0]) };
    let shutdown_wr = unsafe { std::fs::File::from_raw_fd(pipefds[1]) };

    let reader_master = match master.try_clone() {
        Ok(m) => m,
        Err(e) => {
            let _ = send_pty_output(
                &writer,
                exec_id,
                format!("clone master: {e}\r\n").into_bytes(),
            );
            let _ = send_exit(&writer, exec_id, -1, 0);
            return;
        }
    };

    // The load-bearing line: registered BEFORE this function returns
    // to the control loop, so every subsequent PtyInput/PtyResize/
    // PtyClose frame finds the entry.
    if let Ok(mut map) = registry.lock() {
        map.insert(
            exec_id,
            PtyEntry {
                master,
                _shutdown_wr: shutdown_wr,
            },
        );
    }

    let (refusal, entries) = (writer.clone(), registry.clone());
    let worker = try_spawn("tty exec", move || {
        if let Err(e) = run_tty_exec(req, writer, registry, slave, reader_master, shutdown_rd) {
            eprintln!("proxenos-agent-entrypoint: tty exec error: {e}");
        }
    });
    if worker.is_none() {
        if let Ok(mut map) = entries.lock() {
            map.remove(&exec_id);
        }
        let _ = send_pty_output(&refusal, exec_id, format!("{NO_THREAD}\r\n").into_bytes());
        let _ = send_exit(&refusal, exec_id, -1, 0);
    }
}

/// The blocking half of a tty exec, on its own worker thread: spawn
/// the child on the slave, shuttle master bytes via the reader
/// thread, reap, drain, clean the registry up, and send the exit
/// frame.
fn run_tty_exec(
    req: proxenos_proto::sandbox_control::ExecRequest,
    writer: std::sync::Arc<std::sync::Mutex<DaemonStream>>,
    registry: PtyRegistry,
    slave: std::fs::File,
    reader_master: std::fs::File,
    shutdown_rd: std::fs::File,
) -> Result<(), String> {
    use std::process::{Command, Stdio};

    let exec_id = req.exec_id;
    let mut cmd = Command::new(&req.argv[0]);
    cmd.args(&req.argv[1..]);
    cmd.envs(parse_kv_env(&req.env));
    if !req.working_dir.is_empty() {
        cmd.current_dir(&req.working_dir);
    }
    // All three stdio slots are the slave. dup2 clears O_CLOEXEC on
    // the child side; the parent-held dups are dropped with `cmd`
    // below — load-bearing, because the master only reports EOF/EIO
    // once EVERY slave descriptor is closed.
    let (sin, sout) = match (slave.try_clone(), slave.try_clone()) {
        (Ok(a), Ok(b)) => (a, b),
        _ => {
            if let Ok(mut map) = registry.lock() {
                map.remove(&exec_id);
            }
            let _ = send_pty_output(&writer, exec_id, b"clone pty slave failed\r\n".to_vec());
            return send_exit(&writer, exec_id, -1, 0);
        }
    };
    cmd.stdin(Stdio::from(sin));
    cmd.stdout(Stdio::from(sout));
    cmd.stderr(Stdio::from(slave));
    // SAFETY (pre_exec): the closure runs in the forked child after
    // stdio is dup2'd onto fds 0-2 and uses only async-signal-safe
    // syscalls. setsid() makes the child a session leader (it cannot
    // already be one — it is a fresh fork of a non-leader), which is
    // required for TIOCSCTTY; the ioctl then adopts the slave (fd 0)
    // as the controlling terminal so the line discipline can deliver
    // SIGINT/SIGHUP to the child's process group.
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    join_exec_cgroup(&mut cmd);

    // The claim keeps the reaper off this child's status until `wait`.
    let (mut child, claim) = match crate::reaper::spawn_owned(&mut cmd) {
        Ok(c) => c,
        Err(e) => {
            if let Ok(mut map) = registry.lock() {
                map.remove(&exec_id);
            }
            let msg = format!("spawn {}: {e}\r\n", req.argv[0]);
            let _ = send_pty_output(&writer, exec_id, msg.into_bytes());
            return send_exit(&writer, exec_id, -1, 0);
        }
    };
    // Close the parent-held slave dups (see the comment above).
    drop(cmd);

    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
    let reader_writer = writer.clone();
    let reader = try_spawn("tty reader", move || {
        pty_reader_loop(reader_master, shutdown_rd, exec_id, reader_writer);
        let _ = done_tx.send(());
    });
    if reader.is_none() {
        // The dropped `reader_master` leaves the registry's master alone, so
        // the kill, not a hangup, ends the child: the leader of its session.
        // SAFETY: kill(2) takes scalars only, and the claim keeps the pid.
        unsafe {
            libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
        }
    }

    let status = child.wait().map_err(|e| format!("wait: {e}"))?;
    drop(claim);
    // Bounded drain: normally the reader hits EIO right after the
    // child dies and signals done immediately. If a grandchild still
    // holds the slave open the master never EOFs — don't wait
    // forever; the registry removal below closes the wake-up pipe,
    // the reader exits, and its dropped master fd delivers the
    // hangup to whatever lingers.
    let _ = done_rx.recv_timeout(std::time::Duration::from_millis(750));
    if let Ok(mut map) = registry.lock() {
        map.remove(&exec_id);
    }
    let Some(reader) = reader else {
        let _ = send_pty_output(&writer, exec_id, format!("{NO_THREAD}\r\n").into_bytes());
        return send_exit(&writer, exec_id, -1, 0);
    };
    let _ = reader.join();

    let (exit_code, signal) = match status.code() {
        Some(c) => (c, 0),
        None => {
            use std::os::unix::process::ExitStatusExt;
            (-1, status.signal().unwrap_or(0))
        }
    };
    send_exit(&writer, exec_id, exit_code, signal)
}

/// Forward PTY master bytes as `PtyOutput` frames until the terminal
/// hangs up (EOF/EIO once every slave fd is closed) or the wake-up
/// pipe's write end drops (`PtyClose` / worker cleanup). Owns the
/// last long-lived master fd besides the registry entry.
fn pty_reader_loop(
    mut master: std::fs::File,
    shutdown_rd: std::fs::File,
    exec_id: i64,
    writer: std::sync::Arc<std::sync::Mutex<DaemonStream>>,
) {
    let mut buf = [0u8; 4096];
    loop {
        let mut fds = [
            libc::pollfd {
                fd: master.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: shutdown_rd.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        // SAFETY: poll reads/writes the two pollfd entries; both fds
        // are owned by this function and stay open across the call.
        let rc = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
        if rc < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        if fds[1].revents != 0 {
            // Wake-up pipe closed: hang up. Bytes still queued in the
            // master are dropped deliberately — the client is gone.
            return;
        }
        if fds[0].revents == 0 {
            continue;
        }
        match master.read(&mut buf) {
            // EIO (or 0) once the child side is fully closed.
            Ok(0) | Err(_) => return,
            Ok(n) => {
                if send_pty_output(&writer, exec_id, buf[..n].to_vec()).is_err() {
                    return;
                }
            }
        }
    }
}

/// Service a `PtyInput` frame: write terminal input to the master of
/// `exec_id`. Unknown exec_id (already exited / closed) is dropped
/// silently — input racing an exit is normal, not an error. The
/// master is dup'd under the lock and written outside it so a
/// blocking write (full input buffer, ^S-stopped child) never holds
/// the registry against the exec workers.
fn pty_write(registry: &PtyRegistry, exec_id: i64, chunk: &[u8]) {
    let dup = registry
        .lock()
        .ok()
        .and_then(|map| map.get(&exec_id).and_then(|e| e.master.try_clone().ok()));
    if let Some(mut f) = dup
        && let Err(e) = f.write_all(chunk)
    {
        eprintln!("proxenos-agent-entrypoint: pty input write (exec {exec_id}): {e}");
    }
}

/// Service a `PtyResize` frame: `TIOCSWINSZ` on the live master.
fn pty_resize(registry: &PtyRegistry, exec_id: i64, rows: u32, cols: u32) {
    if let Ok(map) = registry.lock()
        && let Some(entry) = map.get(&exec_id)
    {
        let r = rows.min(u16::MAX as u32) as u16;
        let c = cols.min(u16::MAX as u32) as u16;
        if let Err(e) = set_winsize(entry.master.as_raw_fd(), r, c) {
            eprintln!("proxenos-agent-entrypoint: pty resize (exec {exec_id}): {e}");
        }
    }
}

/// Service a `PtyClose` frame: drop the registry entry. Closing the
/// wake-up pipe's write end makes the reader exit and drop the last
/// master fd, which delivers SIGHUP to the child's session (see
/// [`PtyEntry`]). The child's eventual exit still produces its
/// `ExitFrame` through the worker's `wait()`.
fn pty_close(registry: &PtyRegistry, exec_id: i64) {
    if let Ok(mut map) = registry.lock() {
        map.remove(&exec_id);
    }
}

fn run_argv(cmd: &str, args: &[String]) -> ! {
    // CommandExt::exec replaces the current process image; on
    // success it does not return. The Err arm fires only when
    // the requested binary cannot be loaded (ENOENT, EACCES, etc.).
    let err = Command::new(cmd).args(args).exec();
    eprintln!("proxenos-agent-entrypoint: exec {cmd}: {err}");
    std::process::exit(127);
}

// ============================================================
// In-sandbox egress relay (v1.0/3.4)
// ============================================================

/// Bring the loopback interface (`lo`) UP in the current network
/// namespace — the in-namespace equivalent of `ip link set lo up`.
///
/// A fresh sandbox netns has `lo` present but administratively DOWN on
/// both backends — youki 0.6.0 (unlike runc) doesn't bring it up in the
/// Linux container netns, and the fresh AVF guest has no init to bring it
/// up either — so the egress relay's loopback address (`127.0.0.2:3128`)
/// is otherwise unbindable / undialable (`ENETUNREACH`). We `SIOCGIFFLAGS`
/// to read the current flags, OR in `IFF_UP`, and `SIOCSIFFLAGS` to apply
/// (`IFF_RUNNING` is kernel-managed for `lo` — setting it is unnecessary).
///
/// Requires `CAP_NET_ADMIN`, sourced differently per backend: on the
/// **Linux container** path the daemon grants it to a relay-wired init
/// (egress and/or inference) for exactly this bring-up (every unwired
/// sandbox stays capless) and the caller drops it immediately afterward
/// ([`drop_all_capabilities`], gated in [`start_relays`]); on the **VM
/// guests** the entrypoint is VM-root and already holds it — no grant. The
/// Firecracker guest drops every capability right after (future/0182); the
/// AVF and HCS guests keep them (the VM boundary is the isolation;
/// `docs/future/0011`).
fn bring_up_loopback() -> io::Result<()> {
    // `struct ifreq` laid out for the flags ioctls. The real struct is
    // `ifr_name[IFNAMSIZ]` followed by a 16-byte union; for
    // SIOCG/SIOCSIFFLAGS only the name and the first union field
    // (`ifr_flags`, a c_short) are read/written. The trailing pad keeps
    // this at least the kernel's `sizeof(struct ifreq)` so the ioctl's
    // copy_to/from_user stays in bounds.
    #[repr(C)]
    struct IfReq {
        name: [libc::c_char; libc::IFNAMSIZ],
        flags: libc::c_short,
        _pad: [u8; 22],
    }

    // Closes its fd on every return path.
    struct OwnedFd(libc::c_int);
    impl Drop for OwnedFd {
        fn drop(&mut self) {
            // SAFETY: self.0 is an fd we opened and still own.
            unsafe { libc::close(self.0) };
        }
    }

    // SAFETY: socket(2) takes no pointer arguments; returns an fd or -1.
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let guard = OwnedFd(fd);

    // SAFETY: an all-zero IfReq is a valid C struct (empty NUL-padded
    // name, zero flags).
    let mut req: IfReq = unsafe { std::mem::zeroed() };
    req.name[0] = b'l' as libc::c_char;
    req.name[1] = b'o' as libc::c_char;

    // SAFETY: SIOCGIFFLAGS reads the name and writes flags into a
    // `struct ifreq` at the pointer; IfReq is layout-compatible and at
    // least kernel-`ifreq`-sized. The request value is cast to the
    // ioctl arg type (`c_ulong` on gnu, `c_int` on musl) via `as _`.
    let rc = unsafe { libc::ioctl(guard.0, libc::SIOCGIFFLAGS as _, &mut req as *mut IfReq) };
    if rc < 0 {
        return Err(io::Error::last_os_error());
    }
    req.flags |= libc::IFF_UP as libc::c_short;
    // SAFETY: SIOCSIFFLAGS reads a `struct ifreq` at the pointer; same
    // layout + sizing guarantee as the GET above.
    let rc = unsafe { libc::ioctl(guard.0, libc::SIOCSIFFLAGS as _, &req as *const IfReq) };
    if rc < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Drop ALL capabilities from this (single-threaded) process: clear the
/// calling thread's effective / permitted / inheritable sets via `capset`.
///
/// Called from [`start_relays`] only. The **Linux container** relay path
/// calls it right after [`bring_up_loopback`] so the `CAP_NET_ADMIN` the
/// daemon granted a relay-wired init to bring `lo` up is not retained for
/// the init's serving life — the init needs no caps to pump relay bytes or
/// dispatch the control channel. The **Firecracker guest** calls it on
/// every boot, after [`drop_bounding_and_ambient_capabilities`]
/// (future/0182). The AVF and HCS guests do NOT: they are VM-root by
/// design, and the VM boundary is the isolation (`docs/future/0011`).
///
/// A thread may always shrink its own cap sets (no `CAP_SETPCAP` needed),
/// and `no_new_privileges` does not block *dropping* caps. We clear
/// permitted, so the cap can never be re-raised into effective (that would
/// need it in permitted, or `CAP_SETPCAP` to add it — neither of which we
/// have); even a later user-namespace escape finds an empty
/// effective+permitted set. On the container tier the bounding set is left
/// as the daemon set it (`{CAP_NET_ADMIN}`): emptying it needs
/// `CAP_SETPCAP`, and it is inert anyway — with NNP set, file caps can't
/// elevate an exec, and a cleared permitted set can't be re-grown. Being single-threaded here, clearing
/// this thread's sets means every thread/child spawned afterward inherits
/// the empty set.
fn drop_all_capabilities() -> io::Result<()> {
    // `libc` does not expose `capset`/`__user_cap_*`, so define the kernel
    // ABI structs locally and invoke the raw syscall (mirrors how this
    // file hand-rolls `SockaddrVm` for the vsock connect).
    const LINUX_CAPABILITY_VERSION_3: u32 = 0x2008_0522;
    #[repr(C)]
    struct CapHeader {
        version: u32,
        pid: libc::c_int,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CapData {
        effective: u32,
        permitted: u32,
        inheritable: u32,
    }

    let hdr = CapHeader {
        version: LINUX_CAPABILITY_VERSION_3,
        pid: 0, // 0 == the calling thread
    };
    // The v3 ABI reads a two-element data array (caps 0..31 and 32..63).
    let data = [CapData {
        effective: 0,
        permitted: 0,
        inheritable: 0,
    }; 2];
    // SAFETY: SYS_capset reads a v3 header + a 2-element data array (the
    // shape `LINUX_CAPABILITY_VERSION_3` requires); both are valid,
    // correctly typed, and live for the call. Zeroing only drops caps,
    // which is always permitted for one's own thread.
    let rc = unsafe { libc::syscall(libc::SYS_capset, &hdr as *const CapHeader, data.as_ptr()) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Empty this (single-threaded) process's ambient and bounding capability
/// sets — the Firecracker guest's PID 1 only (future/0182), which holds
/// CAP_SETPCAP until [`drop_all_capabilities`] runs. `PR_CAPBSET_DROP`
/// answers `EINVAL` past the kernel's last capability, which ends the walk;
/// any other error fails the drop.
fn drop_bounding_and_ambient_capabilities() -> io::Result<()> {
    // SAFETY: prctl with scalar arguments only.
    if unsafe {
        libc::prctl(
            libc::PR_CAP_AMBIENT,
            libc::PR_CAP_AMBIENT_CLEAR_ALL,
            0,
            0,
            0,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    for cap in 0..64 {
        // SAFETY: prctl with scalar arguments only.
        if unsafe { libc::prctl(libc::PR_CAPBSET_DROP, cap, 0, 0, 0) } != 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(libc::EINVAL) && cap > 0 {
                return Ok(());
            }
            return Err(e);
        }
    }
    Ok(())
}

/// Best-effort thread count for this process, via `/proc/self/task`.
///
/// Used to guard the single-threaded precondition of the per-thread cap
/// drop. Returns `None` if `/proc/self/task` can't be read (e.g. a
/// landlock ruleset that doesn't allow `/proc`) — the caller then falls
/// back to the structural single-threaded guarantee documented at the
/// drop site rather than failing closed on an unobservable condition.
fn own_thread_count() -> Option<usize> {
    let n = std::fs::read_dir("/proc/self/task").ok()?.count();
    (n > 0).then_some(n)
}

/// Start the in-sandbox relays the daemon wired: the egress relay
/// (v1.0/3.4), the inference pump (v1.0/phase-7), and — on the VM
/// transports only — the SSH-agent relay (gortyn/3.3).
///
/// Each is gated on its env var — `PROXENOS_EGRESS_PROXY` carries the
/// loopback address the egress relay binds (e.g. `127.0.0.2:3128`,
/// injected alongside the harness's `http(s)_proxy` vars);
/// `PROXENOS_INFERENCE_LISTEN` carries the address the inference pump
/// binds (`127.0.0.1:52002`, what the recipe-translated `*_BASE_URL`
/// points the harness at); `PROXENOS_AGENT_LISTEN` carries the path of
/// the guest-local Unix socket the agent arm binds (what the backend's
/// `SSH_AUTH_SOCK` names, see [`agent_listen_path`]). All three are
/// **dumb byte pumps**: each accepted connection is spliced to the
/// matching daemon channel — egress to the daemon egress proxy (UDS
/// `/run/proxenos/egress.sock` / vsock [`EGRESS_VSOCK_PORT`]), inference
/// to the daemon endpoint (UDS [`INFERENCE_SOCKET_PATH`] / vsock
/// [`INFERENCE_VSOCK_PORT`]), the agent to the daemon's agent door (vsock
/// [`AGENT_VSOCK_PORT`]). No protocol parsing here; the daemon attributes
/// each connection structurally (the per-sandbox socket / per-VM listener
/// IS the identity).
///
/// Best-effort: missing env vars (nothing wired) or a bind failure
/// return quietly — the harness then lacks that path (fail-closed). Each
/// accept loop runs on a detached thread for the process lifetime.
fn start_relays(transport: Transport, armed_guest: bool) {
    let egress_addr = std::env::var("PROXENOS_EGRESS_PROXY").ok();
    let inference_addr = std::env::var("PROXENOS_INFERENCE_LISTEN").ok();
    let agent_path = agent_listen_path(transport, std::env::var("PROXENOS_AGENT_LISTEN").ok());
    let tcp_relays = egress_addr.is_some() || inference_addr.is_some();
    // The sandbox `lo` is administratively DOWN on every backend — youki
    // 0.6.0 leaves the container netns `lo` down (unlike runc), and a fresh
    // VM guest has no init to bring it up — so dialing any loopback relay
    // address fails ENETUNREACH. Bring `lo` up before binding (and, on both
    // Linux tiers, before the capability drop below takes CAP_NET_ADMIN).
    // Best-effort: log and continue on failure — that yields fail-closed
    // relays (unreachable), not a retained capability. Only the two TCP
    // relays need it; the agent arm is a filesystem socket.
    if tcp_relays && let Err(e) = bring_up_loopback() {
        eprintln!("proxenos-agent-entrypoint: bring up lo for relays: {e}");
    }
    // Which inits drop, and why the gate is the transport and the FC
    // signal, NEVER the env vars (the VM backends set them too):
    //
    // - Linux container (`Transport::Uds`): the relay env vars are set
    //   exactly when the daemon wired the channel(s), which is exactly when
    //   `capabilities_for` granted this init a transient `CAP_NET_ADMIN` for
    //   the `lo` bring-up above (the grant condition is egress-wired OR
    //   inference-wired; `agent_path` is `None` on this transport by
    //   construction) — so drop ALL caps now and the init serves its whole
    //   life at zero caps (matching the unwired lockdown).
    // - Firecracker guest (`armed_guest`, future/0182): PID 1 is guest root
    //   with the full set and no daemon grant. After the prelude (mounts,
    //   the pids cgroup, `lo`) nothing it does needs one, so it ALWAYS drops,
    //   the bounding and ambient sets too: a uid-0 exec gets permitted =
    //   bounding back, so clearing the thread's sets alone would hand every
    //   exec the full set again (no_new_privs' no-gain rule is the only other
    //   thing in the way).
    // - AVF and HCS guests: real root in the VM, the VM boundary is the
    //   isolation, and in-guest hardening is the deferred docs/future/0011
    //   decision — no drop.
    let drop_caps = match transport {
        Transport::Uds => tcp_relays,
        Transport::Vsock { .. } => armed_guest,
    };
    if drop_caps {
        // The drop is per-thread (`capset(pid=0)`); it covers the whole
        // process only because we are SINGLE-THREADED here: run() →
        // run_daemon() up to this point is straight-line syscalls
        // (mount_shares_from_cmdline, apply_exec_cgroup_from_cmdline,
        // apply_landlock_from_env, install_termination_handlers,
        // discover_identity) that spawn no threads; the relay threads and
        // the reaper are spawned AFTER the drop. Guard that load-bearing
        // invariant: if we can observe >1 thread, a sibling would retain the
        // caps — refuse to serve rather than leak them.
        if let Some(n) = own_thread_count()
            && n > 1
        {
            eprintln!(
                "proxenos-agent-entrypoint: {n} threads before cap drop; refusing to \
                 serve (a sibling thread would keep its capabilities)"
            );
            std::process::exit(64);
        }
        // Security-critical: a failed drop means we would serve while still
        // holding capabilities, so abort rather than continue. The bounding
        // set first: emptying it needs CAP_SETPCAP, which the capset below
        // takes away.
        if armed_guest && let Err(e) = drop_bounding_and_ambient_capabilities() {
            eprintln!("proxenos-agent-entrypoint: drop bounding/ambient caps: {e}");
            std::process::exit(64);
        }
        if let Err(e) = drop_all_capabilities() {
            eprintln!("proxenos-agent-entrypoint: drop caps: {e}");
            std::process::exit(64);
        }
    }
    if let Some(addr) = egress_addr {
        spawn_relay_listener("egress", &addr, transport, connect_egress_upstream);
    }
    if let Some(addr) = inference_addr {
        spawn_relay_listener("inference", &addr, transport, connect_inference_upstream);
    }
    if let Some(path) = agent_path {
        spawn_agent_listener(&path, transport);
    }
}

/// The agent relay arm's gate (gortyn/3.3 P3-29a): `PROXENOS_AGENT_LISTEN`
/// names the guest-local socket the arm binds, and it is honoured on the
/// VM transports ONLY. On the container transport `SSH_AUTH_SOCK` names
/// the daemon's bind-mounted listener directly and the backend sets no
/// gate; were the variable to reach a container init anyway (a recipe's
/// literal env), the arm must still not exist there — the transport, not
/// the variable, is the gate, exactly like the cap-drop above. Pure over
/// its inputs so the table test pins the predicate without touching the
/// process environment.
fn agent_listen_path(transport: Transport, configured: Option<String>) -> Option<String> {
    match transport {
        Transport::Vsock { .. } => configured.filter(|p| !p.is_empty()),
        Transport::Uds => None,
    }
}

/// Bind the guest-local SSH-agent socket at `path` and serve its accept
/// loop on a detached thread, splicing each accepted client to a fresh
/// vsock connection to the daemon's agent door
/// ([`connect_agent_upstream`]). The third relay arm beside egress and
/// inference — a dumb byte pump like them: no agent-protocol parsing
/// here, and the guest asserts nothing (the daemon attributes the
/// connection by its per-VM listener; a request names a KEY, never a
/// sandbox). Bind failure logs and continues: with no socket there is no
/// `IdentityAgent` target and `ssh` has no key — fail-closed, the same
/// posture as a TCP relay that failed to bind. No guest-side connection
/// cap: the daemon's per-sandbox budget governs and an excess connection
/// reads EOF.
fn spawn_agent_listener(path: &str, transport: Transport) {
    let listener = match bind_agent_socket(std::path::Path::new(path)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("proxenos-agent-entrypoint: agent relay bind {path}: {e}");
            return;
        }
    };
    std::thread::spawn(move || {
        serve_agent_listener(
            listener,
            transport,
            std::sync::Arc::new(connect_agent_upstream),
        );
    });
}

/// Bind a listening Unix socket that is published at `path` at 0600: bind
/// under a sibling temp name, `chmod`, then `rename` into place (a bound
/// socket inode moves with its name on Linux), so the canonical name — the
/// one `SSH_AUTH_SOCK` and the stanza's `IdentityAgent` point at — never
/// exists wider than 0600. The temp name is briefly visible at the umask's
/// mode before the chmod; inside this one-root-trust-domain VM that is the
/// same defence-in-depth footing as the mode itself. A
/// stale socket at either name (a previous boot's, on a persistent
/// directory) is unlinked first; the guest's `/run/proxenos` is a fresh
/// tmpfs, so this is belt-and-braces. Within the one-trust-domain VM the
/// mode is defence in depth, not the boundary — every process there is
/// root; the VM boundary is the isolation.
fn bind_agent_socket(path: &std::path::Path) -> Result<std::os::unix::net::UnixListener, String> {
    use std::os::unix::fs::PermissionsExt as _;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("{}: not a file path", path.display()))?;
    let staged = path.with_file_name(format!(".{name}.{}", std::process::id()));
    for p in [&staged, path] {
        match std::fs::remove_file(p) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("unlink stale {}: {e}", p.display())),
        }
    }
    let listener = std::os::unix::net::UnixListener::bind(&staged)
        .map_err(|e| format!("bind {}: {e}", staged.display()))?;
    let publish = std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("chmod 0600 {}: {e}", staged.display()))
        .and_then(|()| {
            std::fs::rename(&staged, path)
                .map_err(|e| format!("rename into {}: {e}", path.display()))
        });
    if let Err(e) = publish {
        let _ = std::fs::remove_file(&staged);
        return Err(e);
    }
    Ok(listener)
}

/// How the agent accept loop reaches its upstream. Production passes
/// [`connect_agent_upstream`]; the hermetic test substitutes a tempdir
/// echo socket — the vsock dial has no loopback stand-in on a test host,
/// so the loop itself is only exercisable through this seam.
type AgentUpstreamDial =
    std::sync::Arc<dyn Fn(Transport) -> Result<DaemonStream, String> + Send + Sync>;

/// The agent arm's accept loop: thread-per-connection (the exec-worker
/// precedent), each client spliced to a fresh upstream by [`relay_pump`].
/// A refused dial drops the client, which reads EOF at once — the daemon
/// listener's own behaviour for a full queue, seen from one hop further
/// in. Transient accept faults log and keep the listener.
fn serve_agent_listener(
    listener: std::os::unix::net::UnixListener,
    transport: Transport,
    connect: AgentUpstreamDial,
) {
    for stream in listener.incoming() {
        match stream {
            Ok(client) => {
                let connect = connect.clone();
                try_spawn("agent", move || match connect(transport) {
                    Ok(upstream) => relay_pump("agent", client, upstream),
                    Err(e) => eprintln!("proxenos-agent-entrypoint: agent connect: {e}"),
                });
            }
            Err(e) => {
                eprintln!("proxenos-agent-entrypoint: agent accept: {e}");
            }
        }
    }
}

/// Start the thread of one connection or one exec. A guest with no thread left
/// loses only that one: `work` is dropped, and with it every socket it holds.
/// `std::thread::spawn` would panic instead: in an accept loop that ends the
/// relay for as long as the sandbox lives, in the control loop the sandbox.
fn try_spawn(
    label: &str,
    work: impl FnOnce() + Send + 'static,
) -> Option<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .spawn(work)
        .inspect_err(|e| eprintln!("proxenos-agent-entrypoint: {label} thread: {e}"))
        .ok()
}

/// Connect the agent relay's upstream: vsock [`AGENT_VSOCK_PORT`] on the
/// host CID, on either VM tier. The container transport has no upstream
/// here by design — there `SSH_AUTH_SOCK` IS the daemon's bind-mounted
/// listener — and [`agent_listen_path`] never starts the arm on it, so
/// this arm is unreachable; it refuses rather than dials anything.
fn connect_agent_upstream(transport: Transport) -> Result<DaemonStream, String> {
    match transport {
        Transport::Uds => Err(
            "the agent relay has no upstream on the container transport (SSH_AUTH_SOCK \
             names the bind-mounted daemon listener there)"
                .to_string(),
        ),
        Transport::Vsock {
            cid, data_pieces, ..
        } => DaemonStream::connect_data_port(cid, AGENT_VSOCK_PORT, data_pieces),
    }
}

/// Bind `addr` and serve its accept loop on a detached thread, splicing
/// each accepted client to a fresh upstream from `connect`. Shared by the
/// egress relay and the inference pump (thread-per-connection, the
/// exec-worker precedent).
fn spawn_relay_listener(
    label: &'static str,
    addr: &str,
    transport: Transport,
    connect: fn(Transport) -> Result<DaemonStream, String>,
) {
    let listener = match std::net::TcpListener::bind(addr) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("proxenos-agent-entrypoint: {label} relay bind {addr}: {e}");
            return;
        }
    };
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(client) => {
                    try_spawn(label, move || {
                        relay_one(label, client, transport, connect);
                    });
                }
                Err(e) => {
                    eprintln!("proxenos-agent-entrypoint: {label} accept: {e}");
                }
            }
        }
    });
}

/// Connect the egress relay's upstream to the daemon egress endpoint:
/// the bind-mounted UDS (Linux container) or vsock [`EGRESS_VSOCK_PORT`]
/// (macOS AVF guest). Reuses [`DaemonStream`]'s Uds/Vsock byte-stream
/// wrapper so the pump in [`relay_one`] is transport-agnostic.
fn connect_egress_upstream(transport: Transport) -> Result<DaemonStream, String> {
    match transport {
        Transport::Uds => UnixStream::connect(EGRESS_SOCKET_PATH)
            .map(DaemonStream::Unix)
            .map_err(|e| format!("connect {EGRESS_SOCKET_PATH}: {e}")),
        Transport::Vsock {
            cid, data_pieces, ..
        } => DaemonStream::connect_data_port(cid, EGRESS_VSOCK_PORT, data_pieces),
    }
}

/// Connect the inference pump's upstream to the daemon inference channel
/// (v1.0/phase-7): the per-sandbox UDS surfacing at
/// [`INFERENCE_SOCKET_PATH`] (Linux container) or vsock
/// [`INFERENCE_VSOCK_PORT`] (macOS AVF guest). The egress analogue is
/// [`connect_egress_upstream`].
fn connect_inference_upstream(transport: Transport) -> Result<DaemonStream, String> {
    match transport {
        Transport::Uds => UnixStream::connect(INFERENCE_SOCKET_PATH)
            .map(DaemonStream::Unix)
            .map_err(|e| format!("connect {INFERENCE_SOCKET_PATH}: {e}")),
        Transport::Vsock {
            cid, data_pieces, ..
        } => DaemonStream::connect_data_port(cid, INFERENCE_VSOCK_PORT, data_pieces),
    }
}

/// Splice one accepted TCP client to a daemon channel, copying bytes in
/// both directions until either side closes. Each direction owns an
/// independent `try_clone`d fd so the two copy loops don't contend on a
/// single handle. `connect` selects the upstream (egress proxy or
/// inference channel) over `transport` (UDS / vsock).
fn relay_one(
    label: &'static str,
    client: std::net::TcpStream,
    transport: Transport,
    connect: fn(Transport) -> Result<DaemonStream, String>,
) {
    let upstream = match connect(transport) {
        Ok(u) => u,
        Err(e) => {
            eprintln!("proxenos-agent-entrypoint: {label} connect: {e}");
            return;
        }
    };
    relay_pump(label, client, upstream);
}

/// The accepted side of a relay: what [`relay_pump`] needs from a client
/// stream and nothing more — a second owning handle for the second copy
/// direction, and the client's completion rule when the upstream stops.
/// TCP may keep uploading after the upstream half-closes its reply; an
/// agent server's EOF is terminal, so its client reader must also stop.
trait RelayClient: Read + Write + Send + Sized + 'static {
    fn try_clone(&self) -> io::Result<Self>;
    fn finish_upstream(&self) -> io::Result<()>;
}

impl RelayClient for std::net::TcpStream {
    fn try_clone(&self) -> io::Result<Self> {
        std::net::TcpStream::try_clone(self)
    }
    fn finish_upstream(&self) -> io::Result<()> {
        self.shutdown(std::net::Shutdown::Write)
    }
}

impl RelayClient for UnixStream {
    fn try_clone(&self) -> io::Result<Self> {
        UnixStream::try_clone(self)
    }
    fn finish_upstream(&self) -> io::Result<()> {
        // An agent client may keep its write half open after the daemon
        // refuses it. Wake the cloned client reader as well as forwarding
        // EOF, or both relay workers and their descriptors stay alive
        // outside the daemon's connection budget until that client closes.
        self.shutdown(std::net::Shutdown::Both)
    }
}

/// Bidirectionally splice an accepted `client` and a connected
/// `upstream`. Client EOF half-closes the upstream and drains its reply;
/// upstream EOF applies the client's completion rule before joining the
/// other worker. Each direction owns an independent `try_clone`d fd so
/// the two copy loops don't contend on a single handle. Factored out of
/// [`relay_one`] so the byte-pump is
/// unit-testable without a real egress endpoint; `label` names the arm
/// in the failure log.
fn relay_pump<C: RelayClient>(label: &'static str, client: C, upstream: DaemonStream) {
    let client_to_up = match client.try_clone() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("proxenos-agent-entrypoint: {label} client clone: {e}");
            return;
        }
    };
    let up_to_client = match upstream.try_clone() {
        Ok(u) => u,
        Err(e) => {
            eprintln!("proxenos-agent-entrypoint: {label} upstream clone: {e}");
            return;
        }
    };

    // client -> upstream on a worker thread.
    let pump = try_spawn(label, move || {
        let mut src = client_to_up;
        let mut dst = upstream;
        let _ = io::copy(&mut src, &mut dst);
        let _ = dst.shutdown_write();
    });
    let Some(pump) = pump else {
        return;
    };

    // upstream -> client on this thread.
    let mut src = up_to_client;
    let mut dst = client;
    let _ = io::copy(&mut src, &mut dst);
    let _ = dst.finish_upstream();

    let _ = pump.join();
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- the harness image disk token (release-readiness harness image) ----

    const U1: &str = "0f2e4c6a-8b1d-4e3f-9a5b-7c9d1e2f3a4b";
    const U2: &str = "11111111-2222-4333-8444-555555555555";

    #[test]
    fn a_disk_token_parses_old_and_new() {
        let old = parse_disk_token("/dev/vdb:/harness:old").unwrap();
        assert_eq!(
            old,
            DiskToken {
                dev: "/dev/vdb",
                guest: "/harness",
                format: None
            }
        );
        let token = format!("/dev/sdb:/harness:new:{U1}:{U2}");
        let new = parse_disk_token(&token).unwrap();
        let format = new.format.expect("a new image carries its format");
        assert_eq!(format.fs_uuid_text, U1);
        assert_eq!(format.hash_seed, U2);
        assert_eq!(format.fs_uuid[0], 0x0f);
        assert_eq!(format.fs_uuid[15], 0x4b);
    }

    /// A parent guest path mounts before any path under it, whatever its
    /// kind: a workspace share at `/root` before the harness image at
    /// `/root/.claude` (else it would hide the image), the image before a
    /// tmpfs under it; equal depths keep the kind order, then the index.
    #[test]
    fn mounts_are_planned_parent_first() {
        let toks = parse_cmdline(
            "proxenos.transport=vsock \
             proxenos.disk.0=/dev/vdb:/root/.claude:old \
             proxenos.tmpfs.0=/root/.claude/cache:1024 \
             proxenos.mount9p.1=564:proxenos_share_1:/data:rw \
             proxenos.mount9p.0=564:proxenos_share_0:/root:rw \
             proxenos.tmpfs.1=/tmp:2048",
        );
        let guests: Vec<_> = plan_mounts(&toks)
            .unwrap()
            .iter()
            .map(|m| m.guest().to_owned())
            .collect();
        assert_eq!(
            guests,
            [
                "/root",
                "/data",
                "/tmp",
                "/root/.claude",
                "/root/.claude/cache"
            ]
        );
    }

    /// A token the host never writes is refused, never half-applied: no
    /// device outside `/dev/<lowercase alnum>`, `new` only with both UUIDs,
    /// `old` with none, no extra field, canonical UUIDs only.
    #[test]
    fn a_malformed_disk_token_is_refused() {
        for bad in [
            "/dev/vdb:/harness".to_string(),
            "/dev/vdb:/harness:new".to_string(),
            format!("/dev/vdb:/harness:new:{U1}"),
            format!("/dev/vdb:/harness:old:{U1}:{U2}"),
            format!("/dev/vdb:/harness:new:{U1}:{U2}:x"),
            format!("/dev/vdb:/harness:new:{}:{U2}", U1.to_uppercase()),
            format!("/dev/vdb:/harness:new:{{{U1}}}:{U2}"),
            "/dev/../vda:/harness:old".to_string(),
            "/dev/VDB:/harness:old".to_string(),
            "/dev/:/harness:old".to_string(),
            "vdb:/harness:old".to_string(),
            "/dev/vdb:harness:old".to_string(),
            "/dev/vdb:/harness:fresh".to_string(),
        ] {
            assert!(parse_disk_token(&bad).is_err(), "{bad}");
        }
    }

    /// D18: a format is skipped only when the device already carries an ext4
    /// superblock with THIS launch's host-chosen UUID; anything else (no
    /// magic, another UUID, a short read) leaves the host's `new` in force.
    #[test]
    fn only_this_launchs_own_superblock_skips_the_format() {
        let uuid = parse_uuid_bytes(U1).unwrap();
        let mut head = [0u8; 2048];
        assert!(!already_formatted_by_this_launch(&head, &uuid), "zeroes");
        head[EXT4_MAGIC_AT..EXT4_MAGIC_AT + 2].copy_from_slice(&[0x53, 0xEF]);
        assert!(
            !already_formatted_by_this_launch(&head, &uuid),
            "magic, wrong uuid"
        );
        head[EXT4_UUID_AT..EXT4_UUID_AT + 16].copy_from_slice(&uuid);
        assert!(
            already_formatted_by_this_launch(&head, &uuid),
            "this launch's format"
        );
        let other = parse_uuid_bytes(U2).unwrap();
        assert!(
            !already_formatted_by_this_launch(&head, &other),
            "another launch"
        );
        head[EXT4_MAGIC_AT] = 0;
        assert!(
            !already_formatted_by_this_launch(&head, &uuid),
            "uuid without magic"
        );
        assert!(
            !already_formatted_by_this_launch(&head[..1100], &uuid),
            "short read"
        );
    }

    #[test]
    fn a_pmem_image_mounts_dax_and_a_block_image_does_not() {
        assert_eq!(
            harness_image_mount_data("/dev/vdb"),
            "errors=remount-ro,commit=1"
        );
        assert_eq!(
            harness_image_mount_data("/dev/pmem0"),
            "errors=remount-ro,commit=1,dax=always"
        );
    }

    /// With no harness image mounted, the syncs are no-ops that succeed.
    #[test]
    fn syncing_without_an_image_is_a_no_op() {
        assert_eq!(sync_harness_images(), Ok(()));
    }

    /// The landlock backstop's table (operator, 2026-10-18): a non-enforcing
    /// ruleset is refused on a writable rootfs, and on a read-only one where
    /// the daemon requires landlock (rootless); only root and the VM tiers'
    /// read-only rootfs without the requirement run on.
    #[test]
    fn a_non_enforcing_landlock_is_refused_where_required_or_writable() {
        // (not_enforced, required, rootfs_ro) -> refused
        let rows = [
            ((true, true, true), true),   // rootless container
            ((true, true, false), true),  // rootless, rootfs mount lost
            ((true, false, true), false), // root container, FC guest
            ((true, false, false), true), // writable rootfs, no landlock
            ((false, true, true), false), // enforcing: always runs
            ((false, true, false), false),
            ((false, false, true), false),
            ((false, false, false), false),
        ];
        for ((not_enforced, required, rootfs_ro), refused) in rows {
            assert_eq!(
                refuses_unenforced_landlock(not_enforced, required, rootfs_ro),
                refused,
                "not_enforced={not_enforced} required={required} rootfs_ro={rootfs_ro}"
            );
        }
    }

    /// The controller enables: pids first (a failure fails the setup), memory
    /// best-effort, so a refused memory controller leaves the pids limit on.
    #[test]
    fn a_refused_memory_controller_leaves_the_pids_limit_on() {
        let mut written = Vec::new();
        let memory = enable_exec_controllers(
            |c| {
                written.push(c.to_string());
                if c == "+memory" {
                    Err(io::Error::from(io::ErrorKind::PermissionDenied))
                } else {
                    Ok(())
                }
            },
            true,
            true,
        );
        assert_eq!(memory, Ok(false), "a refused +memory is not a failure");
        assert_eq!(
            written,
            ["+pids", "+memory"],
            "pids enabled on its own first"
        );
        let refused_pids = enable_exec_controllers(
            |c| {
                if c == "+pids" {
                    Err(io::Error::from(io::ErrorKind::PermissionDenied))
                } else {
                    Ok(())
                }
            },
            true,
            true,
        );
        assert!(
            refused_pids.is_err(),
            "a refused +pids still fails the setup"
        );
        let mut only_memory = Vec::new();
        assert_eq!(
            enable_exec_controllers(
                |c| {
                    only_memory.push(c.to_string());
                    Ok(())
                },
                false,
                true
            ),
            Ok(true)
        );
        assert_eq!(only_memory, ["+memory"]);
    }

    /// The exec memory ceiling leaves 256 MiB from 2 GiB up and an eighth
    /// below, so a small guest's execs are never capped at nothing.
    #[test]
    fn exec_memory_ceiling_keeps_a_reserve_and_never_reaches_zero() {
        const MIB: u64 = 1 << 20;
        assert_eq!(exec_memory_ceiling(4096 * MIB), 3840 * MIB);
        assert_eq!(exec_memory_ceiling(2048 * MIB), 1792 * MIB);
        assert_eq!(exec_memory_ceiling(256 * MIB), 224 * MIB);
        assert_eq!(exec_memory_ceiling(128 * MIB), 112 * MIB);
        assert_eq!(exec_memory_ceiling(0), 0);
    }

    #[test]
    fn parse_cmdline_empty_string() {
        let m = parse_cmdline("");
        assert!(m.is_empty());
    }

    #[test]
    fn default_writable_devices_are_dev_nodes_including_null() {
        // git (and any tool that redirects to it) opens /dev/null at
        // startup; it MUST be in the landlock RW device set or a rootless
        // sandbox can't run them. Tripwire against an accidental edit.
        assert!(DEFAULT_WRITABLE_DEVICES.contains(&"/dev/null"));
        assert!(
            DEFAULT_WRITABLE_DEVICES
                .iter()
                .all(|d| d.starts_with("/dev/")),
            "every entry must be an absolute /dev node: {DEFAULT_WRITABLE_DEVICES:?}"
        );
    }

    /// The landlock rule descriptors are `O_PATH`. On the musl target std's
    /// `OpenOptions` turned the requested `O_PATH` into `O_RDONLY` (its
    /// `O_ACCMODE` mask includes `O_PATH` there), which opened the device
    /// itself and cost PID 1 its `/dev/tty` grant. The glibc host build
    /// passes either way; on musl (every guest build) this is the guard:
    /// `cargo test -p proxenos-agent-entrypoint --target
    /// x86_64-unknown-linux-musl landlock_path_fd`.
    #[test]
    fn landlock_path_fd_is_o_path() {
        for path in ["/", "/dev/null"] {
            let fd = landlock_path_fd(path).expect(path);
            // SAFETY: F_GETFL on a descriptor this test owns.
            let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
            assert!(flags >= 0, "F_GETFL {path}: {}", io::Error::last_os_error());
            assert_ne!(
                flags & libc::O_PATH,
                0,
                "{path} not opened O_PATH: {flags:o}"
            );
        }
        let absent = landlock_path_fd("/nonexistent-proxenos-path").unwrap_err();
        assert_eq!(absent.kind(), io::ErrorKind::NotFound);
    }

    /// A writable path never gets the device-node rights; everything else
    /// ABI 5 handles it keeps (tmux needs `MakeSock`, editors `MakeReg`,
    /// `Truncate`, `Refer` for a cross-directory rename).
    #[test]
    fn rw_path_access_leaves_out_device_creation() {
        use landlock::{ABI, Access, AccessFs};
        let rw = rw_path_access(ABI::V5);
        assert!(!rw.contains(AccessFs::MakeChar) && !rw.contains(AccessFs::MakeBlock));
        assert_eq!(
            rw | AccessFs::MakeChar | AccessFs::MakeBlock,
            AccessFs::from_all(ABI::V5)
        );
    }

    #[test]
    fn parse_cmdline_whitespace_only() {
        let m = parse_cmdline("   \t  \n  ");
        assert!(m.is_empty());
    }

    #[test]
    fn parse_cmdline_single_token() {
        let m = parse_cmdline("foo=bar");
        assert_eq!(m.get("foo"), Some(&"bar"));
    }

    #[test]
    fn parse_cmdline_flag_without_value() {
        let m = parse_cmdline("quiet ro foo=bar");
        assert_eq!(m.get("quiet"), Some(&""));
        assert_eq!(m.get("ro"), Some(&""));
        assert_eq!(m.get("foo"), Some(&"bar"));
    }

    #[test]
    fn parse_cmdline_repeated_key_last_wins() {
        // Non-`proxenos.*` keys keep the kernel's own override semantics.
        let m = parse_cmdline("foo=a foo=b foo=c");
        assert_eq!(m.get("foo"), Some(&"c"));
    }

    /// R24 (repo-correctness hardening): a `proxenos.*` key resolves to its
    /// FIRST occurrence, so a token forged by an appended duplicate loses.
    ///
    /// The daemon emits every legitimate `proxenos.*` token before the
    /// `proxenos.env.<i>` carry, which is the only attacker-influenceable
    /// part of the line. Pre-fix this parsed last-wins, so
    /// `proxenos.seccomp=off` appended by a spec env value whose text
    /// contained a space silently disabled the whole in-guest MAC stack
    /// (no_new_privs + landlock + the seccomp allow-list, ADR 0023
    /// decision 5).
    #[test]
    fn a_repeated_proxenos_key_resolves_to_the_first_write() {
        let forged = "proxenos.sandbox_id=real proxenos.seccomp=allowlist \
                      proxenos.transport=vsock proxenos.env.0=X=y \
                      proxenos.seccomp=off proxenos.transport=uds \
                      proxenos.sandbox_id=attacker";
        let m = parse_cmdline(forged);
        assert_eq!(m.get("proxenos.seccomp"), Some(&"allowlist"));
        assert_eq!(m.get("proxenos.transport"), Some(&"vsock"));
        assert_eq!(m.get("proxenos.sandbox_id"), Some(&"real"));
        assert!(
            is_vm_transport(&m),
            "a forged proxenos.transport must not knock the guest off the VM path"
        );
    }

    #[test]
    fn parse_cmdline_value_contains_equals() {
        // splitn(2, '=') keeps everything after the first '='.
        let m = parse_cmdline("env=KEY=VALUE");
        assert_eq!(m.get("env"), Some(&"KEY=VALUE"));
    }

    /// The last value is the one with the highest index, as a number, wherever it
    /// stands on the line. The guest's half of why a sandbox that names one of proxd's
    /// folder lists itself changes nothing; that proxd's own come last is pinned in
    /// proxenos-sandbox (`a_specs_own_landlock_paths_do_not_stand`).
    #[test]
    fn a_variable_that_is_given_twice_takes_its_last_value() {
        apply_env_from_cmdline(
            "proxenos.transport=vsock proxenos.env.10=PROXENOS_LANDLOCK_RW_PATHS=/tmp \
             proxenos.env.9=PROXENOS_LANDLOCK_RW_PATHS=/",
        )
        .unwrap();
        assert_eq!(std::env::var("PROXENOS_LANDLOCK_RW_PATHS").unwrap(), "/tmp");
    }

    #[test]
    fn env_tokens_parse_in_index_order_with_real_shapes() {
        // The `proxenos.env.<i>=<NAME>=<value>` carry (v1.0/4.7): the
        // values the seeded recipe actually injects — a URL with ':',
        // '/', and '=' -free, plus a colon-heavy PATH — must survive
        // the cmdline round-trip, and `prefixed_tokens` + the first-'='
        // split must recover (name, value) pairs in index order.
        let cmdline = "proxenos.transport=vsock console=hvc0 \
             proxenos.env.0=ANTHROPIC_BASE_URL=http://127.0.0.1:8000/v1 \
             proxenos.env.1=PATH=/harness/.npm-global/bin:/usr/local/bin:/usr/bin:/bin";
        let toks = parse_cmdline(cmdline);
        let mut entries = prefixed_tokens(&toks, "proxenos.env.");
        entries.sort_by_key(|(i, _)| *i);
        let pairs: Vec<(&str, &str)> = entries
            .iter()
            .map(|(_, spec)| spec.split_once('=').expect("NAME=value"))
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("ANTHROPIC_BASE_URL", "http://127.0.0.1:8000/v1"),
                (
                    "PATH",
                    "/harness/.npm-global/bin:/usr/local/bin:/usr/bin:/bin"
                ),
            ]
        );
    }

    #[test]
    fn parse_mount9p_token_well_formed() {
        // The FC backend's shape: `<port>:proxenos_share_<i>:<guest>:rw`.
        assert_eq!(
            parse_mount9p_token("52003:proxenos_share_0:/workspace:rw").unwrap(),
            (52003, "proxenos_share_0", "/workspace", false)
        );
        assert_eq!(
            parse_mount9p_token("564:proxenos_mount_2:/harness:ro").unwrap(),
            (564, "proxenos_mount_2", "/harness", true)
        );
    }

    #[test]
    fn parse_mount9p_token_guest_path_may_contain_colon() {
        // `<ro|rw>` peels off the RIGHT (`rsplit_once`), so a ':' in the
        // guest path survives — the shared branch must tolerate a Windows
        // drive letter on the 9.7 arm.
        let (port, aname, guest, ro) =
            parse_mount9p_token("52004:proxenos_share_1:/mnt/c:data:rw").unwrap();
        assert_eq!((port, aname, ro), (52004, "proxenos_share_1", false));
        assert_eq!(guest, "/mnt/c:data");
    }

    #[test]
    fn parse_mount9p_token_malformed_is_rejected() {
        // Too few fields, a non-numeric port, an unknown mode, and an empty
        // guest path all error rather than silently mis-mount.
        assert!(parse_mount9p_token("52003:proxenos_share_0:/workspace").is_err());
        assert!(parse_mount9p_token("52003:proxenos_share_0").is_err());
        assert!(parse_mount9p_token("notaport:proxenos_share_0:/workspace:rw").is_err());
        assert!(parse_mount9p_token("52003:proxenos_share_0:/workspace:append").is_err());
        assert!(parse_mount9p_token("52003:proxenos_share_0::rw").is_err());
    }

    #[test]
    fn parse_cmdline_macos_avf_shape() {
        // Mirrors the cmdline shape produced by the macOS AVF
        // backend's `create()` path (see
        // crates/proxenos-sandbox/src/backend/native_macos_vm.rs).
        let cmd = "proxenos.sandbox_id=11111111-2222-3333-4444-555555555555 \
                   proxenos.nonce=00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff \
                   proxenos.transport=vsock \
                   console=hvc0 root=/dev/vda ro \
                   init=/sbin/proxenos-agent-entrypoint \
                   FOO=bar BAZ=qux";
        let m = parse_cmdline(cmd);
        assert_eq!(
            m.get("proxenos.sandbox_id"),
            Some(&"11111111-2222-3333-4444-555555555555")
        );
        assert_eq!(m.get("proxenos.transport"), Some(&"vsock"));
        assert_eq!(m.get("console"), Some(&"hvc0"));
        assert_eq!(m.get("FOO"), Some(&"bar"));
    }

    #[test]
    fn identity_from_cmdline_happy_path() {
        let cmd = "proxenos.sandbox_id=11111111-2222-3333-4444-555555555555 \
                   proxenos.nonce=00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff \
                   proxenos.transport=vsock";
        let toks = parse_cmdline(cmd);
        let id = identity_from_cmdline(&toks).expect("happy-path identity");
        assert_eq!(id.sandbox_id[0], 0x11);
        assert_eq!(id.sandbox_id[15], 0x55);
        assert_eq!(id.nonce[0], 0x00);
        assert_eq!(id.nonce[31], 0xff);
        assert!(matches!(
            id.transport,
            Transport::Vsock {
                cid: DAEMON_VSOCK_CID,
                port: DAEMON_VSOCK_PORT,
                ..
            }
        ));
    }

    #[test]
    fn identity_from_cmdline_missing_sandbox_id() {
        let toks = parse_cmdline("proxenos.transport=vsock proxenos.nonce=00");
        let err = identity_from_cmdline(&toks).unwrap_err();
        assert!(err.contains("proxenos.sandbox_id missing"), "got: {err}");
    }

    #[test]
    fn identity_from_cmdline_missing_nonce() {
        let toks = parse_cmdline(
            "proxenos.transport=vsock proxenos.sandbox_id=11111111-2222-3333-4444-555555555555",
        );
        let err = identity_from_cmdline(&toks).unwrap_err();
        assert!(err.contains("proxenos.nonce missing"), "got: {err}");
    }

    #[test]
    fn identity_from_cmdline_short_nonce() {
        let toks = parse_cmdline(
            "proxenos.transport=vsock \
             proxenos.sandbox_id=11111111-2222-3333-4444-555555555555 \
             proxenos.nonce=deadbeef",
        );
        let err = identity_from_cmdline(&toks).unwrap_err();
        assert!(err.contains("nonce expected 64 hex chars"), "got: {err}");
    }

    #[test]
    fn a_disk_tool_gets_none_of_the_environment() {
        let name = ["NEXTEST", "HOME", "CARGO"]
            .into_iter()
            .find(|name| std::env::var_os(name).is_some())
            .expect("INSTRUMENT: this test has an environment");
        let unset = format!("[ -z \"${{{name}+x}}\" ]");
        run_tool("/bin/sh", &["-c", &unset], &[0]).unwrap();
    }

    #[test]
    fn mounts_wait_for_the_answer_only_on_hvsock_with_the_word() {
        for (cmdline, waits) in [
            (
                "proxenos.transport=hvsock proxenos.mounts=after-ready",
                true,
            ),
            ("proxenos.transport=hvsock", false),
            ("proxenos.transport=hvsock proxenos.mounts=first", false),
            (
                "proxenos.transport=vsock proxenos.mounts=after-ready",
                false,
            ),
            ("proxenos.mounts=after-ready", false),
        ] {
            assert_eq!(
                mounts_after_ready(&parse_cmdline(cmdline)),
                waits,
                "{cmdline}"
            );
        }
    }

    /// Owed release-readiness/t6/03: the mounts are what `ready` does. proxd's side
    /// of the socket sees none while it holds its answer back, one after the
    /// answer, and none at all after a refusal or a closed connection.
    #[test]
    fn nothing_is_mounted_before_the_host_says_ready() {
        use proxenos_proto::ipc::{ClientFrame, ServerFrame, client_frame, server_frame};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let ready = server_frame::Body::SandboxControlReady(Default::default());
        let refusal = server_frame::Body::Error(proxenos_proto::ipc::Error {
            code: "permission_denied".into(),
            message: "no".into(),
        });
        for (answer, mounts) in [(Some(ready), 1), (Some(refusal), 0), (None, 0)] {
            let (mut guest, mut host) = UnixStream::pair().unwrap();
            let mounted = Arc::new(AtomicUsize::new(0));
            let seen = Arc::clone(&mounted);
            let accepted = answer.is_some() && mounts == 1;
            let guest = std::thread::spawn(move || {
                say_hello(&mut guest, &build_hello_frame([7; 16], [9; 32]), || {
                    seen.fetch_add(1, Ordering::SeqCst);
                })
            });
            let hello: ClientFrame = recv_framed(&mut host).unwrap();
            assert!(matches!(
                hello.body,
                Some(client_frame::Body::SandboxControlHello(_))
            ));
            // Long enough for a guest that does not wait to have mounted.
            std::thread::sleep(Duration::from_millis(100));
            assert_eq!(mounted.load(Ordering::SeqCst), 0, "before the answer");
            if let Some(body) = answer {
                let frame = ServerFrame {
                    request_id: 1,
                    body: Some(body),
                };
                send_framed(&mut host, &frame).unwrap();
            }
            drop(host);
            let said = guest.join().unwrap();
            assert_eq!(said.is_ok(), accepted, "{said:?}");
            assert_eq!(mounted.load(Ordering::SeqCst), mounts, "after the answer");
        }
    }

    #[test]
    fn is_vm_transport_accepts_vsock_and_hvsock_only() {
        // The kernel-cmdline VM paths (AVF vsock + HCS hvsock) gate identity,
        // env, and mounts on cmdline tokens; the container path (UDS / no
        // transport token) must not.
        assert!(is_vm_transport(&parse_cmdline("proxenos.transport=vsock")));
        assert!(is_vm_transport(&parse_cmdline("proxenos.transport=hvsock")));
        assert!(!is_vm_transport(&parse_cmdline("proxenos.transport=uds")));
        assert!(!is_vm_transport(&parse_cmdline("console=ttyS0")));
        assert!(!is_vm_transport(&parse_cmdline("")));
    }

    #[test]
    fn parse_cmdline_windows_hcs_shape() {
        // Mirrors the cmdline the Windows HCS backend's `create()` emits (see
        // crates/proxenos-sandbox/src/backend/native_windows_vm.rs): `console=ttyS0`,
        // the VHDX boot tokens `root=/dev/sda ro rootwait init=/sbin/proxenos-init`,
        // `transport=hvsock`, and the namespaced `proxenos.env.<i>=` tokens.
        let cmd = "console=ttyS0 \
                   proxenos.sandbox_id=11111111-2222-3333-4444-555555555555 \
                   proxenos.nonce=00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff \
                   proxenos.transport=hvsock root=/dev/sda ro rootwait init=/sbin/proxenos-init \
                   proxenos.env.0=FOO=bar";
        let m = parse_cmdline(cmd);
        assert_eq!(m.get("proxenos.transport"), Some(&"hvsock"));
        assert_eq!(m.get("console"), Some(&"ttyS0"));
        assert_eq!(m.get("root"), Some(&"/dev/sda"));
        assert_eq!(m.get("init"), Some(&"/sbin/proxenos-init"));
        assert!(is_vm_transport(&m));
        // hvsock routes through the same transport-agnostic identity builder as
        // vsock — the dial target is host CID 2:52000 either way.
        let id = identity_from_cmdline(&m).expect("hvsock identity");
        assert_eq!(id.sandbox_id[0], 0x11);
        assert_eq!(id.sandbox_id[15], 0x55);
        assert!(matches!(
            id.transport,
            Transport::Vsock {
                cid: DAEMON_VSOCK_CID,
                port: DAEMON_VSOCK_PORT,
                ..
            }
        ));
    }

    // v1.0/3.4: the egress relay byte-pump. Hermetic — loopback
    // TCP + a tempdir UDS echo server stand in for the harness client
    // and the daemon egress socket; no root, no sandbox.
    #[test]
    fn relay_forwards_bytes_both_directions() {
        use std::net::{Shutdown, TcpListener, TcpStream};
        use std::os::unix::net::{UnixListener, UnixStream};

        let sock = std::env::temp_dir().join(format!("proxenos-relay-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&sock);
        let uds = UnixListener::bind(&sock).unwrap();

        // Upstream "daemon egress socket": echo bytes until EOF.
        let uds_thread = std::thread::spawn(move || {
            let (mut conn, _) = uds.accept().unwrap();
            let mut buf = [0u8; 1024];
            loop {
                let n = match conn.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                if conn.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
        });

        // Relay the accepted TCP connection to the UDS echo server. Drive
        // `relay_pump` directly with a hand-built `DaemonStream::Unix` so
        // the byte-pump is exercised without the fixed egress endpoint
        // `relay_one`/`connect_egress_upstream` would otherwise dial.
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = tcp.local_addr().unwrap().port();
        let relay_sock = sock.clone();
        let relay_thread = std::thread::spawn(move || {
            let (server_side, _) = tcp.accept().unwrap();
            let upstream = DaemonStream::Unix(UnixStream::connect(&relay_sock).unwrap());
            relay_pump("egress", server_side, upstream);
        });

        // Harness side: connect, send, half-close, read the echo back.
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let msg = b"egress relay round trip";
        client.write_all(msg).unwrap();
        client.shutdown(Shutdown::Write).unwrap();
        let mut got = Vec::new();
        client.read_to_end(&mut got).unwrap();
        assert_eq!(&got, msg, "relay did not round-trip bytes");

        let _ = relay_thread.join();
        let _ = uds_thread.join();
        let _ = std::fs::remove_file(&sock);
    }

    // ============================================================
    // gortyn/3.3 P3-29a: the SSH-agent relay arm. Hermetic — a tempdir
    // UDS stands in for the daemon's vsock agent door; the arm's own
    // listener is the real `bind_agent_socket` + `serve_agent_listener`.
    // ============================================================

    /// A fresh per-test directory under the platform temp dir (the
    /// crate has no tempfile dev-dep; `sun_path` is short here).
    fn scratch_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("proxenos-agent-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The agent arm's gate is the TRANSPORT, never the variable alone:
    /// the container tier's `SSH_AUTH_SOCK` names the bind-mounted daemon
    /// listener, so a `PROXENOS_AGENT_LISTEN` that reaches a container init
    /// (a recipe's literal env) starts nothing there; on a VM transport the
    /// configured path is the socket, and an empty value is no gate.
    #[test]
    fn agent_listen_path_is_honoured_on_vm_transports_only() {
        let vsock = Transport::Vsock {
            cid: DAEMON_VSOCK_CID,
            port: DAEMON_VSOCK_PORT,
            data_pieces: false,
        };
        let path = Some("/run/proxenos/agent.sock".to_string());
        assert_eq!(agent_listen_path(vsock, path.clone()), path);
        assert_eq!(agent_listen_path(Transport::Uds, path), None);
        assert_eq!(agent_listen_path(vsock, None), None);
        assert_eq!(agent_listen_path(vsock, Some(String::new())), None);
    }

    /// The `relay_forwards_bytes_both_directions` template with the agent
    /// arm's real listener on the client side: `ssh` connects to the bound
    /// `SSH_AUTH_SOCK`, the loop dials the upstream once per client, bytes
    /// round-trip both ways, the loop survives its first client (a second
    /// one is served), the socket publishes at 0600 with no staged name
    /// left beside it.
    #[test]
    fn agent_relay_forwards_bytes_both_directions() {
        use std::os::unix::fs::PermissionsExt as _;
        use std::os::unix::net::{UnixListener, UnixStream};

        let dir = scratch_dir("fwd");
        let up = dir.join("up.sock");
        let uds = UnixListener::bind(&up).unwrap();
        // Upstream "daemon agent door": echo bytes until EOF, one client
        // after another.
        let uds_thread = std::thread::spawn(move || {
            for conn in uds.incoming().take(2) {
                let mut conn = conn.unwrap();
                let mut buf = [0u8; 1024];
                loop {
                    let n = match conn.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    if conn.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
            }
        });

        let agent = dir.join("agent.sock");
        let listener = bind_agent_socket(&agent).unwrap();
        let mode = std::fs::metadata(&agent).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "agent socket mode");
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with('.'))
            .collect();
        assert!(
            leftovers.is_empty(),
            "staged name left behind: {leftovers:?}"
        );

        let dial_target = up.clone();
        let dial: AgentUpstreamDial = std::sync::Arc::new(move |t| {
            assert!(matches!(t, Transport::Vsock { .. }));
            UnixStream::connect(&dial_target)
                .map(DaemonStream::Unix)
                .map_err(|e| e.to_string())
        });
        let transport = Transport::Vsock {
            cid: DAEMON_VSOCK_CID,
            port: DAEMON_VSOCK_PORT,
            data_pieces: false,
        };
        std::thread::spawn(move || serve_agent_listener(listener, transport, dial));

        for msg in [&b"agent relay round trip"[..], &b"second client"[..]] {
            let mut client = UnixStream::connect(&agent).unwrap();
            client
                .set_read_timeout(Some(std::time::Duration::from_secs(20)))
                .unwrap();
            client.write_all(msg).unwrap();
            client.shutdown(std::net::Shutdown::Write).unwrap();
            let mut got = Vec::new();
            client.read_to_end(&mut got).unwrap();
            assert_eq!(&got, msg, "relay did not round-trip bytes");
        }

        let _ = uds_thread.join();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An agent server's EOF ends BOTH relay workers, even if the client
    /// leaves its write half open after reading EOF. The old half-close
    /// forwarded EOF but kept the client reader blocked and its parent
    /// worker waiting in `join`, outside the daemon's connection budget.
    #[test]
    fn agent_relay_reaps_both_workers_on_upstream_eof_while_client_stays_open() {
        use std::net::Shutdown;
        use std::sync::mpsc;
        use std::time::Duration;

        let timeout = Duration::from_secs(5);
        let (mut client, relay_client) = UnixStream::pair().unwrap();
        client.set_read_timeout(Some(timeout)).unwrap();
        let (upstream, mut daemon) = UnixStream::pair().unwrap();
        daemon.write_all(b"agent reply before EOF").unwrap();
        let (done_tx, done_rx) = mpsc::channel();
        let relay = std::thread::spawn(move || {
            relay_pump("agent", relay_client, DaemonStream::Unix(upstream));
            // relay_pump joins its client-reader worker before returning.
            let _ = done_tx.send(());
        });
        drop(daemon);

        let mut reply = Vec::new();
        let read_result = client.read_to_end(&mut reply);
        // Keep this socket's write half OPEN until after recording whether
        // the workers finished. Dropping it earlier hides the regression.
        let completed_while_client_open = done_rx.recv_timeout(timeout).is_ok();

        // Release the blocked reader on the regressed implementation before
        // asserting anything. Cleanup has its own bound, so a failure cannot
        // leave this test hung on the same join it is meant to discriminate.
        let _ = client.shutdown(Shutdown::Both);
        drop(client);
        if !completed_while_client_open {
            done_rx
                .recv_timeout(timeout)
                .expect("relay did not finish after test cleanup closed the client");
        }
        relay.join().unwrap();

        read_result.expect("client must read the reply and EOF");
        assert_eq!(reply, b"agent reply before EOF");
        assert!(
            completed_while_client_open,
            "both agent relay workers must finish on upstream EOF while the client write half remains open"
        );
    }

    /// TCP relays retain ordinary half-close semantics: an upstream may
    /// finish its reply and still consume the rest of the client's upload.
    /// Applying the agent's terminal close to every RelayClient loses this
    /// upload; keep the Unix-agent fix separate from the two TCP arms.
    #[test]
    fn tcp_relay_keeps_uploading_after_upstream_write_half_close() {
        use std::net::{Shutdown, TcpListener, TcpStream};
        use std::sync::mpsc;
        use std::time::Duration;

        let timeout = Duration::from_secs(5);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client.set_read_timeout(Some(timeout)).unwrap();
        client.set_write_timeout(Some(timeout)).unwrap();
        let (relay_client, _) = listener.accept().unwrap();
        let (upstream, mut daemon) = UnixStream::pair().unwrap();
        daemon.set_read_timeout(Some(timeout)).unwrap();
        daemon.write_all(b"reply finished").unwrap();
        daemon.shutdown(Shutdown::Write).unwrap();
        let (done_tx, done_rx) = mpsc::channel();
        let relay = std::thread::spawn(move || {
            relay_pump("egress", relay_client, DaemonStream::Unix(upstream));
            let _ = done_tx.send(());
        });

        let mut reply = Vec::new();
        let read_result = client.read_to_end(&mut reply);
        let upload_result = client.write_all(b"upload after reply EOF");
        let _ = client.shutdown(Shutdown::Write);
        let mut upload = Vec::new();
        let upload_read_result = daemon.read_to_end(&mut upload);

        // Close both endpoints before any assertions, including on a read
        // timeout or a regressed TCP shutdown that rejects the upload.
        let _ = client.shutdown(Shutdown::Both);
        let _ = daemon.shutdown(Shutdown::Both);
        drop(client);
        drop(daemon);
        done_rx
            .recv_timeout(timeout)
            .expect("TCP relay did not finish after test cleanup");
        relay.join().unwrap();

        read_result.expect("TCP client must read the reply and EOF");
        assert_eq!(reply, b"reply finished");
        upload_result.expect("TCP client must still be able to upload after reply EOF");
        upload_read_result.expect("upstream must read the upload and EOF");
        assert_eq!(upload, b"upload after reply EOF");
    }

    /// owed/release-readiness/t13/218: what one client sent, in pieces, and its
    /// end as an empty piece. The answer, which comes only after that end, goes
    /// back plain. `end` is how the client ends its sending.
    fn relay_sends_the_end<C: RelayClient>(mut client: C, relay_client: C, end: impl FnOnce(&C)) {
        let (upstream, mut daemon) = UnixStream::pair().unwrap();
        daemon
            .set_read_timeout(Some(std::time::Duration::from_secs(20)))
            .unwrap();
        let upstream =
            DaemonStream::pieces(std::fs::File::from(std::os::fd::OwnedFd::from(upstream)))
                .unwrap();
        let relay = std::thread::spawn(move || relay_pump("test", relay_client, upstream));
        client.write_all(b"ask").unwrap();
        let mut sent = [0u8; 24];
        daemon.read_exact(&mut sent).unwrap();
        assert_eq!(&sent, b"\0\x11proxenos-pieces/1\0\x03ask");
        end(&client);
        let mut rest = [0u8; 2];
        daemon
            .read_exact(&mut rest)
            .expect("the client's end, as a piece");
        assert_eq!(rest, [0, 0]);
        daemon.write_all(b"late answer").unwrap();
        drop(daemon);
        let mut got = Vec::new();
        client.read_to_end(&mut got).unwrap();
        assert_eq!(got, b"late answer");
        drop(client);
        relay.join().unwrap();
    }

    fn tcp_pair() -> (std::net::TcpStream, std::net::TcpStream) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        (client, listener.accept().unwrap().0)
    }

    #[test]
    fn agent_relay_sends_its_clients_end() {
        let (client, relay_client) = UnixStream::pair().unwrap();
        relay_sends_the_end(client, relay_client, |c| {
            c.shutdown(std::net::Shutdown::Write).unwrap();
        });
    }

    #[test]
    fn tcp_relay_sends_its_clients_end() {
        let (client, relay_client) = tcp_pair();
        relay_sends_the_end(client, relay_client, |c| {
            c.shutdown(std::net::Shutdown::Write).unwrap();
        });
    }

    /// A client that reset its connection ends like one that closed: the relay
    /// has always shut its sending half after either.
    #[test]
    fn tcp_relay_sends_the_end_of_a_client_that_reset() {
        let (client, relay_client) = tcp_pair();
        let (upstream, mut daemon) = UnixStream::pair().unwrap();
        daemon
            .set_read_timeout(Some(std::time::Duration::from_secs(20)))
            .unwrap();
        let upstream =
            DaemonStream::pieces(std::fs::File::from(std::os::fd::OwnedFd::from(upstream)))
                .unwrap();
        let relay = std::thread::spawn(move || relay_pump("test", relay_client, upstream));
        let linger = libc::linger {
            l_onoff: 1,
            l_linger: 0,
        };
        // SAFETY: `client` owns the fd; the value is a live `linger` of that size.
        let rc = unsafe {
            libc::setsockopt(
                client.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_LINGER,
                (&raw const linger).cast(),
                size_of::<libc::linger>() as libc::socklen_t,
            )
        };
        assert_eq!(rc, 0, "SO_LINGER: {}", io::Error::last_os_error());
        drop(client);
        let mut sent = [0u8; 21];
        daemon.read_exact(&mut sent).unwrap();
        assert_eq!(&sent, b"\0\x11proxenos-pieces/1\0\0");
        drop(daemon);
        relay.join().unwrap();
    }

    /// One write is one piece of at most [`MAX_PIECE`] bytes, and an empty write
    /// is not an end.
    #[test]
    fn a_long_write_goes_out_as_several_pieces() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let mut stream =
            DaemonStream::pieces(std::fs::File::from(std::os::fd::OwnedFd::from(ours))).unwrap();
        let sent: Vec<u8> = (0..40_000u32).map(|n| n as u8).collect();
        let expected = {
            let mut e = b"\0\x11proxenos-pieces/1".to_vec();
            for piece in sent.chunks(16_384) {
                e.extend((piece.len() as u16).to_be_bytes());
                e.extend(piece);
            }
            e.extend([0, 0]);
            e
        };
        let writer = std::thread::spawn(move || {
            assert_eq!(stream.write(&[]).unwrap(), 0);
            stream.write_all(&sent).unwrap();
            stream.shutdown_write().unwrap();
        });
        let mut got = Vec::new();
        theirs.read_to_end(&mut got).unwrap();
        writer.join().unwrap();
        assert!(
            got == expected,
            "{} bytes, want {}",
            got.len(),
            expected.len()
        );
    }

    /// The guest sends pieces only when proxd asks for exactly the format it
    /// knows; it does not start under another.
    #[test]
    fn data_pieces_are_sent_on_request_only() {
        let line = |token: &str| {
            format!(
                "proxenos.transport=vsock \
                 proxenos.sandbox_id=11111111-2222-3333-4444-555555555555 \
                 proxenos.nonce=00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff \
                 {token}"
            )
        };
        for (token, want) in [("", false), ("proxenos.data_pieces=1", true)] {
            let line = line(token);
            let identity = identity_from_cmdline(&parse_cmdline(&line)).unwrap();
            assert!(
                matches!(identity.transport, Transport::Vsock { data_pieces, .. } if data_pieces == want),
                "{token:?}"
            );
        }
        let line = line("proxenos.data_pieces=2");
        let refused = identity_from_cmdline(&parse_cmdline(&line)).err().unwrap();
        assert!(refused.contains("proxenos.data_pieces=\"2\""), "{refused}");
    }

    /// A guest with no thread left loses the connection or the exec that needed
    /// one, never a loop: both accept loops serve the next client once threads are
    /// there again, a pump without its worker closes both ends, and the control
    /// loop refuses a plain and a tty exec and runs the next one. The limit
    /// (`RLIMIT_NPROC`) is the whole process's, so this runs in a child re-exec
    /// of this test binary. Root is exempt from the limit: there the child
    /// reports that it could not take the threads away, and the test fails.
    #[test]
    fn a_relay_outlives_a_guest_without_a_free_thread() {
        const CHILD: &str = "PROXENOS_TEST_NO_THREAD_CHILD";
        if std::env::var_os(CHILD).is_some() {
            no_thread_child();
        }
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "linux::tests::a_relay_outlives_a_guest_without_a_free_thread",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD, "1")
            .output()
            .expect("re-exec the test binary");
        let stderr = String::from_utf8_lossy(&out.stderr);
        for line in [
            "no-thread: agent loop ok",
            "no-thread: tcp loop ok",
            "no-thread: pump ok",
            "no-thread: control loop ok",
        ] {
            assert!(
                stderr.contains(line),
                "want {line:?} (status {:?}); stderr:\n{stderr}",
                out.status
            );
        }
    }

    /// The re-exec'd child of `a_relay_outlives_a_guest_without_a_free_thread`.
    fn no_thread_child() -> ! {
        /// An upstream that says `hi` and hangs up.
        fn greet(_: Transport) -> Result<DaemonStream, String> {
            let (ours, mut theirs) = UnixStream::pair().map_err(|e| e.to_string())?;
            theirs.write_all(b"hi").map_err(|e| e.to_string())?;
            Ok(DaemonStream::Unix(ours))
        }
        /// What a new client of the relay reads until its end.
        fn read_all(client: io::Result<impl Read>) -> String {
            let mut got = String::new();
            match client.and_then(|mut c| c.read_to_string(&mut got)) {
                Ok(_) => got,
                Err(e) => format!("{e}"),
            }
        }
        /// What the daemon reads of one exec of `true`: its text and exit code.
        fn run_true(
            control: &mut UnixStream,
            exec_id: i64,
            tty: bool,
        ) -> Result<(String, i32), String> {
            use proxenos_proto::sandbox_control::SandboxControlFrame;
            use proxenos_proto::sandbox_control::sandbox_control_frame::Body;
            let mut frame = exec_frame(exec_id, &["/bin/true"]);
            if let Some(Body::ExecRequest(req)) = &mut frame.body {
                req.tty = tty;
            }
            send_framed(control, &frame)?;
            let mut said = Vec::new();
            loop {
                let frame: SandboxControlFrame = recv_framed(control)?;
                match frame.body {
                    Some(Body::ExecOutput(out)) => said.extend(out.chunk),
                    Some(Body::PtyOutput(out)) => said.extend(out.chunk),
                    Some(Body::ExitFrame(exit)) => {
                        return Ok((String::from_utf8_lossy(&said).into_owned(), exit.exit_code));
                    }
                    other => return Err(format!("unexpected frame: {other:?}")),
                }
            }
        }
        fn threads(allowed: bool) {
            let mut limit = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            // SAFETY: both calls get one live `rlimit`; the hard limit stays.
            unsafe {
                assert_eq!(libc::getrlimit(libc::RLIMIT_NPROC, &mut limit), 0);
                limit.rlim_cur = if allowed { limit.rlim_max } else { 0 };
                assert_eq!(libc::setrlimit(libc::RLIMIT_NPROC, &limit), 0);
            }
            let started = std::thread::Builder::new().spawn(|| {}).is_ok();
            assert_eq!(started, allowed, "RLIMIT_NPROC did not decide");
        }

        let transport = Transport::Vsock {
            cid: DAEMON_VSOCK_CID,
            port: DAEMON_VSOCK_PORT,
            data_pieces: false,
        };
        let dir = scratch_dir("nothread");
        let path = dir.join("agent.sock");
        let listener = bind_agent_socket(&path).unwrap();
        std::thread::spawn(move || {
            serve_agent_listener(listener, transport, std::sync::Arc::new(greet));
        });
        // The listener binds by address: a port that was free a moment ago.
        let addr = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .unwrap();
        spawn_relay_listener("tcp", &addr.to_string(), transport, greet);
        let agent = || UnixStream::connect(&path);
        let tcp = || std::net::TcpStream::connect(addr);
        assert_eq!(read_all(agent()), "hi");
        assert_eq!(read_all(tcp()), "hi");
        let (mut control, _loop_thread) = spawn_control_loop(dir.clone());
        assert_eq!(run_true(&mut control, 1, false), Ok((String::new(), 0)));

        threads(false);
        let without = (read_all(agent()), read_all(tcp()));
        let (mut client, relay_client) = UnixStream::pair().unwrap();
        let (upstream, mut daemon) = UnixStream::pair().unwrap();
        let pump = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            relay_pump("test", relay_client, DaemonStream::Unix(upstream));
        }));
        let mut rest = Vec::new();
        let ends = (client.read_to_end(&mut rest), daemon.read_to_end(&mut rest));
        let refused = [
            run_true(&mut control, 2, false),
            run_true(&mut control, 3, true),
        ];
        threads(true);

        eprintln!("no-thread: without: {without:?}; pump {pump:?} {ends:?}");
        let (agent, tcp) = (read_all(agent()), read_all(tcp()));
        eprintln!("no-thread: after: agent {agent:?}, tcp {tcp:?}");
        if without.0.is_empty() && agent == "hi" {
            eprintln!("no-thread: agent loop ok");
        }
        if without.1.is_empty() && tcp == "hi" {
            eprintln!("no-thread: tcp loop ok");
        }
        if pump.is_ok() && matches!(ends, (Ok(0), Ok(0))) {
            eprintln!("no-thread: pump ok");
        }
        let next = run_true(&mut control, 4, false);
        eprintln!("no-thread: execs: refused {refused:?}, next {next:?}");
        let said_why = |r: &Result<(String, i32), String>| matches!(r, Ok((why, -1)) if why.contains(NO_THREAD));
        if refused.iter().all(said_why) && next == Ok((String::new(), 0)) {
            eprintln!("no-thread: control loop ok");
        }
        let _ = std::fs::remove_dir_all(&dir);
        std::process::exit(0);
    }

    /// Upstream EOF closes the client: when the daemon side hangs up (the
    /// door refused the connection, or the sandbox is being torn down) the
    /// client must read EOF rather than hang on a half-open socket — the
    /// upstream→client copy ending closes both client directions.
    /// A refused dial is the same from the client's seat: EOF at once.
    #[test]
    fn agent_relay_closes_the_client_on_upstream_eof_or_refused_dial() {
        use std::os::unix::net::{UnixListener, UnixStream};

        let dir = scratch_dir("eof");
        let up = dir.join("up.sock");
        let uds = UnixListener::bind(&up).unwrap();
        // Upstream: accept, write a banner, hang up without reading.
        let uds_thread = std::thread::spawn(move || {
            let (mut conn, _) = uds.accept().unwrap();
            conn.write_all(b"bye").unwrap();
        });

        let agent = dir.join("agent.sock");
        let listener = bind_agent_socket(&agent).unwrap();
        let dial_target = up.clone();
        let dials = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let dials_seen = dials.clone();
        let dial: AgentUpstreamDial = std::sync::Arc::new(move |_| {
            // The first client reaches the upstream; every later one is
            // refused at the dial.
            if dials_seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                UnixStream::connect(&dial_target)
                    .map(DaemonStream::Unix)
                    .map_err(|e| e.to_string())
            } else {
                Err("refused for the test".to_string())
            }
        });
        let transport = Transport::Vsock {
            cid: DAEMON_VSOCK_CID,
            port: DAEMON_VSOCK_PORT,
            data_pieces: false,
        };
        std::thread::spawn(move || serve_agent_listener(listener, transport, dial));

        let deadline = Some(std::time::Duration::from_secs(20));
        let mut client = UnixStream::connect(&agent).unwrap();
        client.set_read_timeout(deadline).unwrap();
        let mut got = Vec::new();
        client
            .read_to_end(&mut got)
            .expect("client must see EOF after upstream hangs up");
        assert_eq!(&got, b"bye");
        let _ = uds_thread.join();

        let mut refused = UnixStream::connect(&agent).unwrap();
        refused.set_read_timeout(deadline).unwrap();
        let mut got = Vec::new();
        refused
            .read_to_end(&mut got)
            .expect("client must see EOF when the dial is refused");
        assert!(got.is_empty());
        assert_eq!(dials.load(std::sync::atomic::Ordering::SeqCst), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ============================================================
    // gortyn/3.3 P3-29b: the SshClientFiles frame (tag 17). Hermetic: a
    // socketpair stands in for the control connection, a tempdir for
    // /run/proxenos; the loop under test is the real `control_loop`.
    // ============================================================

    /// Run `control_loop` over one end of a socketpair on its own thread.
    /// The returned stream is the daemon's side (frames go in with
    /// `send_framed`, replies come back with `recv_framed`); the join
    /// handle yields the loop's own result.
    fn spawn_control_loop(
        dir: std::path::PathBuf,
    ) -> (
        std::os::unix::net::UnixStream,
        std::thread::JoinHandle<Result<(), String>>,
    ) {
        let (a, b) = std::os::unix::net::UnixStream::pair().unwrap();
        b.set_read_timeout(Some(std::time::Duration::from_secs(20)))
            .unwrap();
        let handle = std::thread::spawn(move || {
            let mut stream = DaemonStream::Unix(a);
            let writer = std::sync::Arc::new(std::sync::Mutex::new(stream.try_clone().unwrap()));
            control_loop(&mut stream, &writer, &dir)
        });
        (b, handle)
    }

    fn client_files_frame(
        ssh_config: &[u8],
        known_hosts: &[u8],
    ) -> proxenos_proto::sandbox_control::SandboxControlFrame {
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body;
        proxenos_proto::sandbox_control::SandboxControlFrame {
            body: Some(Body::SshClientFiles(
                proxenos_proto::sandbox_control::SshClientFiles {
                    ssh_config: ssh_config.to_vec(),
                    known_hosts: known_hosts.to_vec(),
                },
            )),
        }
    }

    /// Prove the loop is still serving AFTER an earlier frame: a plain
    /// exec of `/bin/true` must come back as its ExitFrame, then a
    /// ShutdownRequest must end the loop with `Ok(())`. A loop that died
    /// on the earlier frame answers neither.
    fn assert_loop_still_serves(
        daemon: &mut std::os::unix::net::UnixStream,
        loop_thread: std::thread::JoinHandle<Result<(), String>>,
    ) {
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body;
        use proxenos_proto::sandbox_control::{ExecRequest, SandboxControlFrame, ShutdownRequest};
        send_framed(
            daemon,
            &SandboxControlFrame {
                body: Some(Body::ExecRequest(ExecRequest {
                    exec_id: 9,
                    argv: vec!["/bin/true".into()],
                    env: vec![],
                    working_dir: String::new(),
                    wall_time_ms: 0,
                    tty: false,
                    init_rows: 0,
                    init_cols: 0,
                })),
            },
        )
        .unwrap();
        loop {
            let frame: SandboxControlFrame = recv_framed(daemon).unwrap();
            if let Some(Body::ExitFrame(exit)) = frame.body {
                assert_eq!((exit.exec_id, exit.exit_code), (9, 0));
                break;
            }
        }
        send_framed(
            daemon,
            &SandboxControlFrame {
                body: Some(Body::ShutdownRequest(ShutdownRequest {})),
            },
        )
        .unwrap();
        assert_eq!(loop_thread.join().unwrap(), Ok(()));
    }

    fn dot_names(dir: &std::path::Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with('.'))
            .collect()
    }

    /// The happy path: both files land with the frame's bytes at 0644,
    /// nothing staged is left behind, and the loop goes on serving.
    #[test]
    fn ssh_client_files_frame_installs_both_files_at_0644() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch_dir("files");
        let (mut daemon, loop_thread) = spawn_control_loop(dir.clone());
        let stanza = b"Host *\n  IdentityAgent /run/proxenos/agent.sock\n";
        let trust = b"[git.example]:2222 ssh-ed25519 AAAA\n";
        send_framed(&mut daemon, &client_files_frame(stanza, trust)).unwrap();
        assert_loop_still_serves(&mut daemon, loop_thread);

        assert_eq!(std::fs::read(dir.join("known_hosts")).unwrap(), trust);
        assert_eq!(std::fs::read(dir.join("ssh_config")).unwrap(), stanza);
        for name in ["known_hosts", "ssh_config"] {
            let mode = std::fs::metadata(dir.join(name))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o644, "{name} mode");
        }
        assert!(
            dot_names(&dir).is_empty(),
            "staged names left: {:?}",
            dot_names(&dir)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The write ORDER, observed rather than inferred: with `ssh_config`
    /// blocked (a directory squats on its name, so the rename fails
    /// EISDIR) the trust store is already on disk and the stanza never
    /// appears — the sequence is known_hosts first, and it stops at the
    /// first failure. Swap the order in `write_ssh_client_files` and the
    /// stanza's failure comes first: known_hosts is then absent. The loop
    /// keeps serving after the failure.
    #[test]
    fn ssh_client_files_known_hosts_lands_before_the_stanza_and_a_failure_stops_there() {
        let dir = scratch_dir("order");
        std::fs::create_dir(dir.join("ssh_config")).unwrap();
        let (mut daemon, loop_thread) = spawn_control_loop(dir.clone());
        send_framed(&mut daemon, &client_files_frame(b"Host *\n", b"trust\n")).unwrap();
        assert_loop_still_serves(&mut daemon, loop_thread);

        assert_eq!(std::fs::read(dir.join("known_hosts")).unwrap(), b"trust\n");
        assert!(
            std::fs::metadata(dir.join("ssh_config")).unwrap().is_dir(),
            "no stanza file may replace the squatting directory"
        );
        assert!(
            dot_names(&dir).is_empty(),
            "staged names left: {:?}",
            dot_names(&dir)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The other half of the order rule: when the TRUST STORE cannot land
    /// (a directory squats on `known_hosts`), the stanza must be withheld
    /// even though its own write would succeed — a stanza without its
    /// trust store points `GlobalKnownHostsFile` at nothing. Pins "stop
    /// at the first failure", which the order test alone cannot see.
    #[test]
    fn ssh_client_files_a_trust_store_failure_withholds_the_stanza() {
        let dir = scratch_dir("withhold");
        std::fs::create_dir(dir.join("known_hosts")).unwrap();
        let (mut daemon, loop_thread) = spawn_control_loop(dir.clone());
        send_framed(&mut daemon, &client_files_frame(b"Host *\n", b"trust\n")).unwrap();
        assert_loop_still_serves(&mut daemon, loop_thread);

        assert!(std::fs::metadata(dir.join("known_hosts")).unwrap().is_dir());
        assert!(
            !dir.join("ssh_config").exists(),
            "the stanza must not be installed without its trust store"
        );
        assert!(
            dot_names(&dir).is_empty(),
            "staged names left: {:?}",
            dot_names(&dir)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A target that cannot be written at all (the "directory" is a
    /// regular file, so every create fails ENOTDIR — uid-independent,
    /// unlike a read-only directory that root would ignore): neither
    /// file appears and the loop keeps serving. The absent stanza is the
    /// fail-closed state.
    #[test]
    fn ssh_client_files_write_failure_leaves_neither_file_and_the_loop_continues() {
        let parent = scratch_dir("nodir");
        let dir = parent.join("run");
        std::fs::write(&dir, b"not a directory").unwrap();
        let (mut daemon, loop_thread) = spawn_control_loop(dir.clone());
        send_framed(&mut daemon, &client_files_frame(b"Host *\n", b"trust\n")).unwrap();
        assert_loop_still_serves(&mut daemon, loop_thread);

        assert!(!dir.join("known_hosts").exists());
        assert!(!dir.join("ssh_config").exists());
        let names: Vec<_> = std::fs::read_dir(&parent)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec!["run".to_string()]);
        let _ = std::fs::remove_dir_all(&parent);
    }

    // ============================================================
    // gortyn/6.2 P6-10: the ONE hardened writer (`publish_run_file`), which
    // tag 17's files and tag 18's notice share. Hermetic: a scratch dir
    // stands in for /run/proxenos, a sibling file for "anything a link
    // could point at".
    // ============================================================

    /// `(the scratch dir, a victim OUTSIDE it holding known bytes)`.
    fn run_dir_with_victim(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let parent = scratch_dir(tag);
        let dir = parent.join("run");
        std::fs::create_dir(&dir).unwrap();
        let victim = parent.join("victim");
        std::fs::write(&victim, b"precious").unwrap();
        (dir, victim)
    }

    fn assert_regular_0644(path: &std::path::Path, want: &[u8]) {
        use std::os::unix::fs::PermissionsExt as _;
        let meta = std::fs::symlink_metadata(path).unwrap();
        assert!(
            meta.file_type().is_file(),
            "{} must be a regular file, not {:?}",
            path.display(),
            meta.file_type()
        );
        assert_eq!(
            meta.permissions().mode() & 0o777,
            0o644,
            "{}",
            path.display()
        );
        assert_eq!(std::fs::read(path).unwrap(), want, "{}", path.display());
    }

    /// A symlink planted at the FINAL name is replaced by the published
    /// file, never written through: `rename(2)` acts on the entry. Pinned
    /// for every name the daemon publishes (tag 17's two, tag 18's one, tag
    /// 21's one).
    /// The splice that replaces the rename with a write to the final path
    /// turns this red (the victim is overwritten).
    #[test]
    fn publish_run_file_replaces_a_symlink_at_the_final_name_never_following_it() {
        for name in [
            "agent-refusal",
            "egress-refusal",
            "known_hosts",
            "ssh_config",
        ] {
            let (dir, victim) = run_dir_with_victim(&format!("final-{name}"));
            std::os::unix::fs::symlink(&victim, dir.join(name)).unwrap();
            publish_run_file(&dir, name, b"published\n").unwrap();
            assert_regular_0644(&dir.join(name), b"published\n");
            assert_eq!(std::fs::read(&victim).unwrap(), b"precious", "{name}");
            assert!(dot_names(&dir).is_empty(), "{name}: {:?}", dot_names(&dir));
            let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        }
    }

    /// An entry planted at the STAGING name the writer draws is never
    /// opened: `O_CREAT | O_EXCL | O_NOFOLLOW` refuses it, the writer draws
    /// a fresh name, and the planted entry — a symlink to the victim, a
    /// dangling one, a regular file — is left exactly as it was. When every
    /// name drawn is taken the publish fails and the final name is never
    /// created. Dropping `O_EXCL` for `create + truncate` (with or without
    /// `O_NOFOLLOW`) turns this red.
    #[test]
    fn publish_run_file_never_opens_an_entry_planted_at_its_staging_name() {
        let (dir, victim) = run_dir_with_victim("staged");
        let planted = dir.join(".agent-refusal.planted");
        let dangling = dir.join(".agent-refusal.dangling");
        let squatter = dir.join(".agent-refusal.squatter");
        std::os::unix::fs::symlink(&victim, &planted).unwrap();
        std::os::unix::fs::symlink(dir.join("nowhere"), &dangling).unwrap();
        std::fs::write(&squatter, b"squatted").unwrap();

        let mut drawn = ["planted", "dangling", "squatter", "fresh"].into_iter();
        publish_run_file_via(&dir, "agent-refusal", b"line\n", || {
            Ok(drawn.next().unwrap().to_owned())
        })
        .unwrap();
        assert_regular_0644(&dir.join("agent-refusal"), b"line\n");
        assert_eq!(std::fs::read(&victim).unwrap(), b"precious");
        assert_eq!(std::fs::read_link(&planted).unwrap(), victim);
        assert!(
            !dir.join("nowhere").exists(),
            "the dangling link was followed"
        );
        assert_eq!(std::fs::read(&squatter).unwrap(), b"squatted");

        // Every name taken: a bounded refusal, the final name untouched.
        let mut again = std::iter::repeat("planted");
        let refused = publish_run_file_via(&dir, "agent-refusal", b"other\n", || {
            Ok(again.next().unwrap().to_owned())
        })
        .unwrap_err();
        assert!(refused.contains("already taken"), "{refused}");
        assert_regular_0644(&dir.join("agent-refusal"), b"line\n");
        assert_eq!(std::fs::read(&victim).unwrap(), b"precious");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    /// The staging names come from `getrandom(2)`: sixteen lowercase hex
    /// digits, fresh on every draw — never the old `.{name}.{pid}`, which
    /// anything in the guest could predict and pre-plant.
    #[test]
    fn random_suffix_is_sixteen_hex_digits_and_fresh_each_draw() {
        let draws: std::collections::HashSet<String> =
            (0..64).map(|_| random_suffix().unwrap()).collect();
        assert_eq!(draws.len(), 64, "64 draws of 64 bits never collide");
        for draw in &draws {
            assert_eq!(draw.len(), 16, "{draw}");
            assert!(
                draw.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                "{draw}"
            );
            assert_ne!(draw, &std::process::id().to_string());
        }
    }

    fn refusal_notice_frame(line: &[u8]) -> proxenos_proto::sandbox_control::SandboxControlFrame {
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body;
        proxenos_proto::sandbox_control::SandboxControlFrame {
            body: Some(Body::AgentRefusalNotice(
                proxenos_proto::sandbox_control::AgentRefusalNotice {
                    line: line.to_vec(),
                },
            )),
        }
    }

    /// gortyn/6.2 P6-10, frame → file: a tag-18 frame's bytes land as
    /// `agent-refusal` at 0644 through the shared writer, a later frame
    /// replaces them (the newest wins), an EMPTY line is a fault that
    /// writes nothing and leaves the previous notice, and a symlink planted
    /// at the name is replaced, never followed. The loop keeps serving.
    #[test]
    fn refusal_notice_frames_install_the_latest_line_and_ignore_an_empty_one() {
        let (dir, victim) = run_dir_with_victim("notice");
        std::os::unix::fs::symlink(&victim, dir.join(crate::AGENT_REFUSAL_FILENAME)).unwrap();
        let (mut daemon, loop_thread) = spawn_control_loop(dir.clone());
        let first = b"proxenos-agent-refusal/1 at=2026-09-29T17:04:31Z reason=a\n";
        let second = b"proxenos-agent-refusal/1 at=2026-09-29T17:04:32Z reason=b\n";
        send_framed(&mut daemon, &refusal_notice_frame(first)).unwrap();
        send_framed(&mut daemon, &refusal_notice_frame(second)).unwrap();
        send_framed(&mut daemon, &refusal_notice_frame(b"")).unwrap();
        assert_loop_still_serves(&mut daemon, loop_thread);

        assert_regular_0644(&dir.join(crate::AGENT_REFUSAL_FILENAME), second);
        assert_eq!(std::fs::read(&victim).unwrap(), b"precious");
        assert!(dot_names(&dir).is_empty(), "{:?}", dot_names(&dir));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    fn egress_notice_frame(content: &[u8]) -> proxenos_proto::sandbox_control::SandboxControlFrame {
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body;
        proxenos_proto::sandbox_control::SandboxControlFrame {
            body: Some(Body::EgressRefusalNotice(
                proxenos_proto::sandbox_control::EgressRefusalNotice {
                    content: content.to_vec(),
                },
            )),
        }
    }

    /// `future/0214`, frame → file: a tag-21 frame's bytes land as
    /// `egress-refusal` at 0644 through the shared writer, a later frame
    /// replaces them, an EMPTY content writes nothing and leaves the previous
    /// file, a symlink planted at the name is replaced, never followed — and
    /// the SSH notice is never touched: an egress frame after a tag-18 one
    /// leaves `agent-refusal` byte-identical (one file per plane).
    #[test]
    fn egress_notice_frames_install_their_own_file_and_never_the_ssh_notice() {
        let (dir, victim) = run_dir_with_victim("egress");
        std::os::unix::fs::symlink(&victim, dir.join(crate::EGRESS_REFUSAL_FILENAME)).unwrap();
        let (mut daemon, loop_thread) = spawn_control_loop(dir.clone());
        let ssh = b"proxenos-agent-refusal/1 at=2026-11-04T21:00:00Z reason=approval_declined\n";
        let first = b"proxenos-egress-refusal/1 at=2026-11-04T21:00:01Z group=unlisted reason=a\n";
        let second = b"proxenos-egress-refusal/1 at=2026-11-04T21:00:01Z group=python reason=a\n\
                       proxenos-egress-refusal/1 at=2026-11-04T21:00:02Z group=unlisted reason=a\n";
        send_framed(&mut daemon, &refusal_notice_frame(ssh)).unwrap();
        send_framed(&mut daemon, &egress_notice_frame(first)).unwrap();
        send_framed(&mut daemon, &egress_notice_frame(second)).unwrap();
        send_framed(&mut daemon, &egress_notice_frame(b"")).unwrap();
        assert_loop_still_serves(&mut daemon, loop_thread);

        assert_regular_0644(&dir.join(crate::EGRESS_REFUSAL_FILENAME), second);
        assert_regular_0644(&dir.join(crate::AGENT_REFUSAL_FILENAME), ssh);
        assert_eq!(std::fs::read(&victim).unwrap(), b"precious");
        assert!(dot_names(&dir).is_empty(), "{:?}", dot_names(&dir));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    /// The writer's syscalls stay inside the in-guest allow-list the
    /// entrypoint arms on ITSELF on the Firecracker tier (`run`, the
    /// `proxenos.seccomp=allowlist` token): tag 17's files moved onto this
    /// writer at gortyn/6.2, so a stray syscall here (`fsync`, `statx`, …)
    /// would silently break them in that guest once its rootdisk carries
    /// this build. Arming jails the caller, so the proof runs in a forked
    /// child (the `clone3_returns_enosys_after_arming` precedent): NO_NEW_PRIVS,
    /// the full allow-list, then one publish; the child's exit code is the
    /// verdict, and the parent reads the file it wrote. x86_64 only, like the
    /// filter (the Firecracker tier's arch).
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn publish_run_file_works_under_the_armed_in_guest_allowlist() {
        let dir = scratch_dir("seccomp");
        // SAFETY: fork() from the test thread; the child only arms the
        // filter, runs the writer and `_exit`s — it never returns into the
        // test harness. glibc's malloc is fork-safe for the child's
        // allocations (the writer formats a staging name).
        match unsafe { libc::fork() } {
            0 => {
                let code = if crate::seccomp_filter::set_no_new_privs().is_err()
                    || crate::seccomp_filter::apply_allowlist().is_err()
                {
                    70
                } else {
                    match publish_run_file(&dir, crate::AGENT_REFUSAL_FILENAME, b"jailed\n") {
                        Ok(()) => 0,
                        Err(_) => 71,
                    }
                };
                // SAFETY: async-signal-safe process exit.
                unsafe { libc::_exit(code) };
            }
            -1 => panic!("fork failed: {}", io::Error::last_os_error()),
            pid => {
                let mut status = 0;
                // SAFETY: waitpid on our own child with a valid status pointer.
                unsafe { libc::waitpid(pid, &mut status, 0) };
                assert!(libc::WIFEXITED(status), "the jailed child was killed");
                assert_eq!(
                    libc::WEXITSTATUS(status),
                    0,
                    "70 = the filter did not arm; 71 = the writer used a syscall off the allow-list"
                );
                assert_regular_0644(&dir.join(crate::AGENT_REFUSAL_FILENAME), b"jailed\n");
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }

    /// The compatibility rule an entrypoint that PREDATES a tag relies on
    /// (P6-10: "an entrypoint that predates tag 18 logs and ignores it"):
    /// a frame whose `body` tag this build does not know decodes to no body,
    /// is logged, and the loop keeps serving the frames after it. Tag 99
    /// stands in for any future tag, exactly as 18 was for older builds.
    #[test]
    fn a_frame_with_an_unknown_tag_is_logged_and_the_loop_keeps_serving() {
        let dir = scratch_dir("unknown-tag");
        let (mut daemon, loop_thread) = spawn_control_loop(dir.clone());
        // `SandboxControlFrame { 99: bytes "x" }`, hand-encoded: key
        // (99 << 3) | 2 = 794 = varint 0x9a 0x06, then length 1 and "x".
        let unknown: &[u8] = &[0x9a, 0x06, 0x01, b'x'];
        let len = u32::try_from(unknown.len()).unwrap().to_be_bytes();
        daemon.write_all(&len).unwrap();
        daemon.write_all(unknown).unwrap();
        assert_loop_still_serves(&mut daemon, loop_thread);
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Tag 17 rides the shared writer end to end: a symlink planted at
    /// `known_hosts` (and at the old predictable staging name) is replaced
    /// or ignored, never followed, and the stanza still lands after it.
    #[test]
    fn ssh_client_files_frame_never_follows_a_planted_link() {
        let (dir, victim) = run_dir_with_victim("files-link");
        std::os::unix::fs::symlink(&victim, dir.join("known_hosts")).unwrap();
        let old_staging = dir.join(format!(".ssh_config.{}", std::process::id()));
        std::os::unix::fs::symlink(&victim, &old_staging).unwrap();
        let (mut daemon, loop_thread) = spawn_control_loop(dir.clone());
        send_framed(&mut daemon, &client_files_frame(b"Host *\n", b"trust\n")).unwrap();
        assert_loop_still_serves(&mut daemon, loop_thread);

        assert_regular_0644(&dir.join("known_hosts"), b"trust\n");
        assert_regular_0644(&dir.join("ssh_config"), b"Host *\n");
        assert_eq!(std::fs::read(&victim).unwrap(), b"precious");
        assert_eq!(std::fs::read_link(&old_staging).unwrap(), victim);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    /// A stale name at the socket path (a regular file here; a previous
    /// boot's socket on a persistent directory in life) is replaced, not
    /// a bind failure; the published inode is the listening socket.
    #[test]
    fn bind_agent_socket_replaces_a_stale_name() {
        use std::os::unix::fs::FileTypeExt as _;
        use std::os::unix::net::UnixStream;

        let dir = scratch_dir("stale");
        let agent = dir.join("agent.sock");
        std::fs::write(&agent, b"stale").unwrap();
        let listener = bind_agent_socket(&agent).unwrap();
        assert!(std::fs::metadata(&agent).unwrap().file_type().is_socket());
        let client = UnixStream::connect(&agent).unwrap();
        let (_accepted, _) = listener.accept().unwrap();
        drop(client);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // v1.0/phase-12 M12.5a: the data-plane self-test status-line core.
    // Hermetic — a loopback TCP server returns a canned HTTP status line in
    // place of the daemon egress proxy / inference endpoint, so `probe_dataplane`
    // is exercised without a real UVM or HvSocket.
    fn serve_canned_status(response: &'static [u8]) -> std::net::SocketAddr {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut conn, _)) = listener.accept() {
                let mut buf = [0u8; 256];
                let _ = conn.read(&mut buf);
                let _ = conn.write_all(response);
            }
        });
        addr
    }

    #[test]
    fn probe_dataplane_accepts_matching_status() {
        let addr = serve_canned_status(b"HTTP/1.1 403 Forbidden\r\n\r\n");
        let mut client = std::net::TcpStream::connect(addr).unwrap();
        let r = probe_dataplane(
            &mut client,
            b"CONNECT blocked.example:443 HTTP/1.1\r\n\r\n",
            "403",
        );
        assert!(r.is_ok(), "expected 403 to match: {r:?}");
    }

    #[test]
    fn probe_dataplane_accepts_inference_200() {
        let addr = serve_canned_status(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        let mut client = std::net::TcpStream::connect(addr).unwrap();
        let r = probe_dataplane(&mut client, b"GET /v1/models HTTP/1.1\r\n\r\n", "200");
        assert!(r.is_ok(), "expected 200 to match: {r:?}");
    }

    #[test]
    fn probe_dataplane_rejects_unexpected_status() {
        // The egress proxy ALLOWED the CONNECT (200) where the self-test
        // demanded a policy denial (403) — a real failure, surfaced as Err.
        let addr = serve_canned_status(b"HTTP/1.1 200 Connection established\r\n\r\n");
        let mut client = std::net::TcpStream::connect(addr).unwrap();
        let r = probe_dataplane(
            &mut client,
            b"CONNECT blocked.example:443 HTTP/1.1\r\n\r\n",
            "403",
        );
        assert!(r.is_err(), "expected a 200/403 mismatch to be an error");
    }

    // ============================================================
    // `--egress-connect` (gortyn/3.2, ADR 0037): the ProxyCommand pump.
    // Hermetic — loopback TCP stands in for the in-guest relay; the
    // tests never dial EGRESS_RELAY_ADDR.
    // ============================================================

    #[test]
    fn egress_connect_pump_copies_both_ways_and_half_closes() {
        use std::net::TcpListener;
        // An echo destination: copies until the client half-closes, then
        // closes its side, which must end the pump.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((conn, _)) = listener.accept() {
                let mut reader = conn.try_clone().unwrap();
                let mut writer = conn;
                let _ = io::copy(&mut reader, &mut writer);
            }
        });
        let upstream = std::net::TcpStream::connect(addr).unwrap();

        // socketpairs stand in for ssh's stdin/stdout pipes.
        let (stdin_reader, mut stdin_writer) = UnixStream::pair().unwrap();
        let (mut stdout_reader, stdout_writer) = UnixStream::pair().unwrap();
        let pump = std::thread::spawn(move || {
            egress_connect_pump(upstream, b"BANNER\n", stdin_reader, stdout_writer);
        });

        // The surplus lands first, before any echoed byte.
        let mut got = [0u8; 7];
        stdout_reader.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"BANNER\n");

        stdin_writer.write_all(b"hello over the tunnel").unwrap();
        let mut echoed = [0u8; 21];
        stdout_reader.read_exact(&mut echoed).unwrap();
        assert_eq!(&echoed, b"hello over the tunnel");

        // ssh closes its end: the pump half-closes the socket, the echo
        // server closes, the pump returns and its stdout end drops → EOF.
        drop(stdin_writer);
        pump.join().unwrap();
        let mut rest = Vec::new();
        stdout_reader.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty(), "nothing after the echo: {rest:?}");
    }

    /// A real `pipe(2)` as `(read end, write end)` — what ssh hands its
    /// ProxyCommand. Socketpairs do not reproduce the `splice` path.
    fn os_pipe() -> (std::fs::File, std::fs::File) {
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: `pipe` fills the two-element array it is handed; on
        // success both descriptors are fresh and owned exactly once by the
        // `File`s built from them.
        let rc = unsafe { libc::pipe(fds.as_mut_ptr()) };
        assert_eq!(rc, 0, "pipe(2): {}", io::Error::last_os_error());
        // SAFETY: fresh descriptors from the successful `pipe` above, each
        // wrapped once.
        unsafe {
            (
                std::fs::File::from_raw_fd(fds[0]),
                std::fs::File::from_raw_fd(fds[1]),
            )
        }
    }

    /// The gortyn/3.2 S8 finding: over REAL pipes, a pump whose
    /// socket→stdout leg is std's `splice` specialization holds the stdout
    /// pipe's mutex while it sleeps for socket data, so a single-threaded
    /// reader (ssh) that must read the banner BEFORE it writes its next
    /// packet blocks in `read(2)` — and the destination, which is waiting
    /// for that packet, never sends the data that would release the
    /// mutex. sshd's shape: it speaks first (the banner rides the surplus)
    /// and then answers only after the client's first bytes. Discriminates
    /// on Linux only (macOS std has no kernel-copy specialization).
    #[test]
    fn egress_connect_pump_never_holds_the_stdout_pipe_against_its_reader() {
        use std::net::TcpListener;
        use std::time::{Duration, Instant};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut conn, _)) = listener.accept() {
                let mut first = [0u8; 5];
                if conn.read_exact(&mut first).is_ok() && &first == b"hello" {
                    let _ = conn.write_all(b"KEXINIT");
                }
                let mut rest = Vec::new();
                let _ = conn.read_to_end(&mut rest);
            }
        });
        let upstream = std::net::TcpStream::connect(addr).unwrap();
        let (stdin_reader, mut stdin_writer) = os_pipe();
        let (mut stdout_reader, stdout_writer) = os_pipe();
        let pump = std::thread::spawn(move || {
            egress_connect_pump(upstream, b"BANNER\n", stdin_reader, stdout_writer);
        });
        // Let the pump reach its blocking socket read with the surplus
        // already sitting in the stdout pipe.
        std::thread::sleep(Duration::from_millis(150));
        let client = std::thread::spawn(move || {
            let mut got = [0u8; 7];
            stdout_reader.read_exact(&mut got).unwrap();
            assert_eq!(&got, b"BANNER\n");
            stdin_writer.write_all(b"hello").unwrap();
            let mut reply = [0u8; 7];
            stdout_reader.read_exact(&mut reply).unwrap();
            assert_eq!(&reply, b"KEXINIT");
            drop(stdin_writer);
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        while !client.is_finished() {
            assert!(
                Instant::now() < deadline,
                "the pump held the stdout pipe's mutex against its reader \
                 (a splice'd socket→pipe copy): the banner was never read, \
                 the destination never got its first bytes"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        client.join().unwrap();
        pump.join().unwrap();
    }

    // ============================================================
    // PTY exec mode (v1.0/8.1). Hermetic: a socketpair stands in for
    // the daemon control connection; real PTYs are unprivileged.
    // ============================================================

    use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
    use proxenos_proto::sandbox_control::{ExecRequest, ExitFrame, SandboxControlFrame};
    use std::time::{Duration, Instant};

    /// (worker-side writer, test-side stream with a read deadline).
    fn test_writer_pair() -> (
        std::sync::Arc<std::sync::Mutex<DaemonStream>>,
        std::os::unix::net::UnixStream,
    ) {
        let (a, b) = std::os::unix::net::UnixStream::pair().unwrap();
        b.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        (
            std::sync::Arc::new(std::sync::Mutex::new(DaemonStream::Unix(a))),
            b,
        )
    }

    fn tty_request(exec_id: i64, argv: &[&str], rows: u32, cols: u32) -> ExecRequest {
        ExecRequest {
            exec_id,
            argv: argv.iter().map(|s| s.to_string()).collect(),
            env: vec!["TERM=dumb".into(), "PATH=/usr/bin:/bin".into()],
            working_dir: String::new(),
            wall_time_ms: 0,
            tty: true,
            init_rows: rows,
            init_cols: cols,
        }
    }

    /// Start a tty exec the way `daemon_main` does: inline setup
    /// (synchronous registration), worker spawned internally.
    fn start_tty_exec(
        req: ExecRequest,
        writer: std::sync::Arc<std::sync::Mutex<DaemonStream>>,
        registry: PtyRegistry,
    ) {
        handle_tty_exec_request(req, writer, registry);
    }

    /// Collect PtyOutput bytes until the ExitFrame arrives; panics on
    /// any other frame kind or on stream timeout.
    fn drain_to_exit(stream: &mut std::os::unix::net::UnixStream) -> (Vec<u8>, ExitFrame) {
        let mut out = Vec::new();
        loop {
            let frame: SandboxControlFrame = recv_framed(stream).expect("control frame");
            match frame.body {
                Some(ScfBody::PtyOutput(po)) => out.extend_from_slice(&po.chunk),
                Some(ScfBody::ExitFrame(ef)) => return (out, ef),
                other => panic!("unexpected frame before exit: {other:?}"),
            }
        }
    }

    /// Accumulate PtyOutput text until `pred` holds (panics on an
    /// early ExitFrame). Used to prove the CHILD is live on the
    /// terminal before sending a control character: signal semantics
    /// (ISIG on 0x03, SIGHUP on master close) apply to the CURRENT
    /// foreground process group at that instant — unlike data, they
    /// do not type-ahead.
    fn read_pty_until<F: Fn(&str) -> bool>(
        stream: &mut std::os::unix::net::UnixStream,
        pred: F,
    ) -> String {
        let mut acc: Vec<u8> = Vec::new();
        loop {
            let frame: SandboxControlFrame = recv_framed(stream).expect("control frame");
            match frame.body {
                Some(ScfBody::PtyOutput(po)) => {
                    acc.extend_from_slice(&po.chunk);
                    let text = String::from_utf8_lossy(&acc).into_owned();
                    if pred(&text) {
                        return text;
                    }
                }
                Some(ScfBody::ExitFrame(ef)) => panic!("early exit: {ef:?}"),
                other => panic!("unexpected frame: {other:?}"),
            }
        }
    }

    /// Wait for the worker to register its PTY entry (input sent
    /// before registration would be dropped).
    fn wait_registered(registry: &PtyRegistry, exec_id: i64) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !registry.lock().unwrap().contains_key(&exec_id) {
            assert!(
                Instant::now() < deadline,
                "PTY entry for exec {exec_id} never registered"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn tty_exec_echoes_input_and_exits_on_ctrl_d() {
        let (writer, mut stream) = test_writer_pair();
        let registry: PtyRegistry = std::sync::Arc::new(std::sync::Mutex::new(HashMap::new()));
        start_tty_exec(
            tty_request(7, &["/bin/cat"], 24, 80),
            writer,
            registry.clone(),
        );

        wait_registered(&registry, 7);
        pty_write(&registry, 7, b"hello\n");
        // 0x04 at line start: canonical-mode EOF — cat's read returns
        // 0 and it exits 0. Proves the line discipline is live (not a
        // pipe) AND that the child consumed the input.
        pty_write(&registry, 7, &[0x04]);

        let (out, exit) = drain_to_exit(&mut stream);
        let text = String::from_utf8_lossy(&out);
        // Two appearances: the line-discipline echo and cat's own
        // write-back (both \r\n-translated by ONLCR).
        assert!(
            text.matches("hello").count() >= 2,
            "expected echo + cat output, got: {text:?}"
        );
        assert_eq!((exit.exit_code, exit.signal), (0, 0));
        assert!(registry.lock().unwrap().is_empty(), "entry not cleaned up");
    }

    #[test]
    fn tty_exec_ctrl_c_raises_sigint_via_line_discipline() {
        let (writer, mut stream) = test_writer_pair();
        let registry: PtyRegistry = std::sync::Arc::new(std::sync::Mutex::new(HashMap::new()));
        start_tty_exec(
            tty_request(8, &["/bin/cat"], 24, 80),
            writer,
            registry.clone(),
        );

        wait_registered(&registry, 8);
        // Signals don't type-ahead: ISIG acts on the foreground
        // process group at the instant the byte is written, so prove
        // cat is live on the terminal first (echo + cat's write-back
        // = two appearances).
        pty_write(&registry, 8, b"ping\n");
        read_pty_until(&mut stream, |t| t.matches("ping").count() >= 2);
        // 0x03 is just a byte on the wire; the PTY's ISIG turns it
        // into SIGINT for the foreground process group — the whole
        // design point (no signal plumbing).
        pty_write(&registry, 8, &[0x03]);

        let (_out, exit) = drain_to_exit(&mut stream);
        assert_eq!((exit.exit_code, exit.signal), (-1, libc::SIGINT));
    }

    #[test]
    fn tty_exec_applies_initial_winsize() {
        let (writer, mut stream) = test_writer_pair();
        let registry: PtyRegistry = std::sync::Arc::new(std::sync::Mutex::new(HashMap::new()));
        start_tty_exec(
            tty_request(9, &["/bin/sh", "-c", "stty size"], 31, 113),
            writer,
            registry.clone(),
        );

        let (out, exit) = drain_to_exit(&mut stream);
        let text = String::from_utf8_lossy(&out);
        assert!(
            text.contains("31 113"),
            "stty did not see the initial winsize: {text:?}"
        );
        assert_eq!((exit.exit_code, exit.signal), (0, 0));
    }

    #[test]
    fn tty_resize_applies_and_close_hangs_up() {
        let (writer, mut stream) = test_writer_pair();
        let registry: PtyRegistry = std::sync::Arc::new(std::sync::Mutex::new(HashMap::new()));
        start_tty_exec(
            tty_request(10, &["/bin/cat"], 24, 80),
            writer,
            registry.clone(),
        );

        wait_registered(&registry, 10);
        pty_resize(&registry, 10, 40, 100);
        {
            let map = registry.lock().unwrap();
            let entry = map.get(&10).expect("live entry");
            let mut ws = libc::winsize {
                ws_row: 0,
                ws_col: 0,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            // SAFETY: TIOCGWINSZ writes a winsize into the struct at
            // the pointer; the fd is a live PTY master.
            let rc =
                unsafe { libc::ioctl(entry.master.as_raw_fd(), libc::TIOCGWINSZ as _, &mut ws) };
            assert_eq!(rc, 0, "TIOCGWINSZ failed");
            assert_eq!((ws.ws_row, ws.ws_col), (40, 100));
        }

        // SIGHUP needs a live session on the terminal (it doesn't
        // type-ahead either): prove cat is foreground first.
        pty_write(&registry, 10, b"ping\n");
        read_pty_until(&mut stream, |t| t.matches("ping").count() >= 2);
        // PtyClose semantics: dropping the entry hangs the terminal
        // up; cat dies of SIGHUP and the exit frame still flows.
        pty_close(&registry, 10);
        let (_out, exit) = drain_to_exit(&mut stream);
        assert_eq!((exit.exit_code, exit.signal), (-1, libc::SIGHUP));
    }

    #[test]
    fn tty_input_sent_before_spawn_is_buffered_not_dropped() {
        // The live-found 8.1 race (AVF validation, workspace-run
        // timing): the control channel is ordered and a client may
        // write terminal input immediately after the exec request
        // (type-ahead), so registration must be SYNCHRONOUS with the
        // request on the control loop — when it happened on the
        // worker thread after spawn, that input hit an unregistered
        // exec_id and was silently dropped. Pin the structural fix:
        // the entry exists the moment handle_tty_exec_request
        // returns, and input written before the child even runs is
        // buffered by the line discipline and delivered.
        let (writer, mut stream) = test_writer_pair();
        let registry: PtyRegistry = std::sync::Arc::new(std::sync::Mutex::new(HashMap::new()));
        start_tty_exec(
            tty_request(12, &["/bin/cat"], 24, 80),
            writer,
            registry.clone(),
        );
        assert!(
            registry.lock().unwrap().contains_key(&12),
            "registration must be synchronous with the exec request"
        );
        pty_write(&registry, 12, b"early-bytes\n");
        pty_write(&registry, 12, &[0x04]);
        let (out, exit) = drain_to_exit(&mut stream);
        let text = String::from_utf8_lossy(&out);
        assert!(
            text.matches("early-bytes").count() >= 2,
            "type-ahead input must reach the child (echo + cat): {text:?}"
        );
        assert_eq!((exit.exit_code, exit.signal), (0, 0));
    }

    #[test]
    fn tty_exec_spawn_failure_reports_error_and_exit() {
        let (writer, mut stream) = test_writer_pair();
        let registry: PtyRegistry = std::sync::Arc::new(std::sync::Mutex::new(HashMap::new()));
        start_tty_exec(
            tty_request(11, &["/nonexistent-proxenos-pty-test"], 24, 80),
            writer,
            registry.clone(),
        );

        let (out, exit) = drain_to_exit(&mut stream);
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("spawn"), "missing spawn error text: {text:?}");
        assert_eq!((exit.exit_code, exit.signal), (-1, 0));
        assert!(registry.lock().unwrap().is_empty());
    }

    // ============================================================
    // owed/release-readiness/t7/05: the per-exec signal. Each pipe-mode
    // exec leads its own process group; `SignalRequest{exec_id}` signals
    // that group and nothing else. Never `exec_id = 0` here: that arm's
    // `kill(-1, ..)` would signal every process the test user owns (it is
    // pinned live, where the entrypoint is the sandbox's PID 1).
    // ============================================================

    fn exec_frame(
        exec_id: i64,
        argv: &[&str],
    ) -> proxenos_proto::sandbox_control::SandboxControlFrame {
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body;
        proxenos_proto::sandbox_control::SandboxControlFrame {
            body: Some(Body::ExecRequest(
                proxenos_proto::sandbox_control::ExecRequest {
                    exec_id,
                    argv: argv.iter().map(|a| a.to_string()).collect(),
                    env: vec![],
                    working_dir: String::new(),
                    wall_time_ms: 0,
                    tty: false,
                    init_rows: 0,
                    init_cols: 0,
                },
            )),
        }
    }

    fn signal_frame(
        exec_id: i64,
        signal: i32,
    ) -> proxenos_proto::sandbox_control::SandboxControlFrame {
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body;
        proxenos_proto::sandbox_control::SandboxControlFrame {
            body: Some(Body::SignalRequest(
                proxenos_proto::sandbox_control::SignalRequest { exec_id, signal },
            )),
        }
    }

    /// A shell that announces itself on stdout, then waits on a forked
    /// `sleep` (the trailing `true` stops the shell exec-ing it): the
    /// `up` chunk proves the exec's group is registered (the entry goes in
    /// before the reader threads start), and the forked `sleep` holds the
    /// stdout pipe, so the exit frame comes only once the whole group is
    /// gone.
    const ANNOUNCED_TREE: [&str; 3] = ["sh", "-c", "echo up; sleep 30; true"];

    /// Read frames until `exec_id`'s `up` chunk; an exit frame first fails.
    fn await_up(daemon: &mut std::os::unix::net::UnixStream, exec_id: i64) {
        use proxenos_proto::sandbox_control::SandboxControlFrame;
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body;
        loop {
            let frame: SandboxControlFrame = recv_framed(daemon).unwrap();
            match frame.body {
                Some(Body::ExecOutput(out)) if out.exec_id == exec_id => {
                    assert_eq!(out.chunk, b"up\n");
                    return;
                }
                Some(Body::ExitFrame(exit)) => panic!("exit before up: {exit:?}"),
                _ => {}
            }
        }
    }

    #[test]
    fn a_per_exec_signal_ends_that_execs_tree_and_spares_its_sibling() {
        use proxenos_proto::sandbox_control::SandboxControlFrame;
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body;
        let dir = scratch_dir("exec-signal");
        let (mut daemon, loop_thread) = spawn_control_loop(dir.clone());
        send_framed(&mut daemon, &exec_frame(1, &ANNOUNCED_TREE)).unwrap();
        await_up(&mut daemon, 1);
        send_framed(&mut daemon, &exec_frame(2, &ANNOUNCED_TREE)).unwrap();
        await_up(&mut daemon, 2);

        // SIGTERM to exec 1: the shell AND its forked sleep must go (the
        // sleep holds the pipe, so a shell-only kill sends no exit frame
        // for 30 s, past the rig's 20 s read timeout).
        let sent = std::time::Instant::now();
        send_framed(&mut daemon, &signal_frame(1, libc::SIGTERM)).unwrap();
        let exit = loop {
            let frame: SandboxControlFrame = recv_framed(&mut daemon).unwrap();
            if let Some(Body::ExitFrame(exit)) = frame.body {
                break exit;
            }
        };
        assert_eq!(
            (exit.exec_id, exit.exit_code, exit.signal),
            (1, -1, libc::SIGTERM),
            "the signalled exec ends, by that signal"
        );
        assert!(sent.elapsed() < std::time::Duration::from_secs(10));

        // Exec 2 is still running: its exit frame comes only from its own
        // signal, and by that signal.
        send_framed(&mut daemon, &signal_frame(2, libc::SIGKILL)).unwrap();
        let exit = loop {
            let frame: SandboxControlFrame = recv_framed(&mut daemon).unwrap();
            if let Some(Body::ExitFrame(exit)) = frame.body {
                break exit;
            }
        };
        assert_eq!((exit.exec_id, exit.signal), (2, libc::SIGKILL));
        assert_loop_still_serves(&mut daemon, loop_thread);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An id with no live exec (never started, or already exited) is a
    /// no-op: no group is signalled and the loop goes on serving.
    #[test]
    fn a_signal_for_an_unknown_exec_is_ignored() {
        let dir = scratch_dir("exec-signal-unknown");
        let (mut daemon, loop_thread) = spawn_control_loop(dir.clone());
        send_framed(&mut daemon, &signal_frame(77, libc::SIGKILL)).unwrap();
        assert_loop_still_serves(&mut daemon, loop_thread);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn proc_pgrp(pid: libc::pid_t) -> Option<libc::pid_t> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // `pid (comm) state ppid pgrp ...`: fields after the last ')'.
        stat.rsplit_once(')')?
            .1
            .split_whitespace()
            .nth(2)?
            .parse()
            .ok()
    }

    /// The group entry's lifetime: present while the exec runs, naming a
    /// group the child leads; gone by the time its exit frame is sent.
    #[test]
    fn an_execs_group_is_registered_while_it_runs_and_gone_at_its_exit() {
        use proxenos_proto::sandbox_control::SandboxControlFrame;
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body;
        let (a, mut daemon) = std::os::unix::net::UnixStream::pair().unwrap();
        daemon
            .set_read_timeout(Some(std::time::Duration::from_secs(20)))
            .unwrap();
        let writer = std::sync::Arc::new(std::sync::Mutex::new(DaemonStream::Unix(a)));
        let groups: ExecGroups = std::sync::Arc::new(std::sync::Mutex::new(HashMap::new()));
        let req = match exec_frame(5, &["sh", "-c", "echo up; sleep 0.5; true"]).body {
            Some(Body::ExecRequest(req)) => req,
            _ => unreachable!(),
        };
        let worker = {
            let groups = groups.clone();
            std::thread::spawn(move || handle_exec_request(req, writer, groups))
        };
        await_up(&mut daemon, 5);
        let pgid = *lock_exec_groups(&groups)
            .get(&5)
            .expect("registered while running");
        assert_eq!(
            proc_pgrp(pgid),
            Some(pgid),
            "the exec child leads its own group"
        );
        loop {
            let frame: SandboxControlFrame = recv_framed(&mut daemon).unwrap();
            if let Some(Body::ExitFrame(exit)) = frame.body {
                assert_eq!((exit.exec_id, exit.exit_code), (5, 0));
                break;
            }
        }
        assert!(
            lock_exec_groups(&groups).is_empty(),
            "removed before the exit frame"
        );
        assert_eq!(worker.join().unwrap(), Ok(()));
    }

    /// The entry goes on an unwind too, whatever panics while it is held.
    #[test]
    fn an_exec_group_entry_is_removed_when_its_holder_unwinds() {
        let groups: ExecGroups = std::sync::Arc::new(std::sync::Mutex::new(HashMap::new()));
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _entry = ExecGroupEntry::insert(&groups, 4, 12345);
            assert_eq!(lock_exec_groups(&groups).get(&4), Some(&12345));
            panic!("test: a panic while the entry is held");
        }));
        assert!(unwound.is_err());
        assert!(lock_exec_groups(&groups).is_empty());
    }

    /// After the leader exits, a backgrounded member still holding the
    /// pipes is reachable by the per-exec signal: the shell exits 0 at
    /// once, its `sleep 30` keeps stdout open (so no exit frame yet), and
    /// a SIGTERM to the exec ends the sleep, closing the pipes — the exit
    /// frame then reports the SHELL's own clean exit.
    #[test]
    fn a_per_exec_signal_reaches_a_member_that_outlives_its_leader() {
        use proxenos_proto::sandbox_control::SandboxControlFrame;
        use proxenos_proto::sandbox_control::sandbox_control_frame::Body;
        let dir = scratch_dir("exec-signal-leaderless");
        let (mut daemon, loop_thread) = spawn_control_loop(dir.clone());
        // The shell prints its own pid, forks the sleep and exits.
        send_framed(
            &mut daemon,
            &exec_frame(3, &["sh", "-c", "echo $$; sleep 30 &"]),
        )
        .unwrap();
        // Stdout only, buffered to the newline: a stderr chunk or a split
        // write must not be parsed as the pid.
        let stdout_disc = proxenos_proto::sandbox_control::exec_output::Stream::Stdout as i32;
        let mut line = Vec::new();
        while !line.contains(&b'\n') {
            let frame: SandboxControlFrame = recv_framed(&mut daemon).unwrap();
            match frame.body {
                Some(Body::ExecOutput(out)) if out.exec_id == 3 && out.stream == stdout_disc => {
                    line.extend_from_slice(&out.chunk);
                }
                Some(Body::ExitFrame(exit)) => panic!("exit before the pid: {exit:?}"),
                _ => {}
            }
        }
        let leader: libc::pid_t = String::from_utf8(line).unwrap().trim().parse().unwrap();
        // Synchronise on the leader being gone (exited and reaped by the
        // worker's wait), not on a sleep: only then is the sleep a member
        // that outlives its leader. Keyed on the leader's start time, so a
        // recycled pid reads as gone rather than as the shell still running.
        let start_time = |pid: libc::pid_t| -> Option<String> {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            // Field 22 (starttime) is the 20th after the `)` that ends comm.
            stat.rsplit_once(')')?
                .1
                .split_whitespace()
                .nth(19)
                .map(str::to_owned)
        };
        let leader_start = start_time(leader);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while leader_start.is_some() && start_time(leader) == leader_start {
            assert!(
                std::time::Instant::now() < deadline,
                "the shell never exited"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let sent = std::time::Instant::now();
        send_framed(&mut daemon, &signal_frame(3, libc::SIGTERM)).unwrap();
        let exit = loop {
            let frame: SandboxControlFrame = recv_framed(&mut daemon).unwrap();
            if let Some(Body::ExitFrame(exit)) = frame.body {
                break exit;
            }
        };
        assert_eq!(
            (exit.exec_id, exit.exit_code, exit.signal),
            (3, 0, 0),
            "the leader had exited cleanly before the signal"
        );
        assert!(sent.elapsed() < std::time::Duration::from_secs(10));
        assert_loop_still_serves(&mut daemon, loop_thread);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
