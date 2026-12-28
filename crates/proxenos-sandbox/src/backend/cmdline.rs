// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The guest kernel command line the three VM backends boot with, assembled
//! in ONE place (`future/0144`).
//!
//! Firecracker, AVF and HCS each put the sandbox's literal env and mount plan
//! on a Linux kernel command line: identity tokens, then `proxenos.env.<i>`,
//! then the mount tokens. Each backend's `create` is compiled on one OS only,
//! so the line used to be assembled inline three times and nothing could
//! measure it off that OS. These functions are cfg-free: each `create` calls
//! them for its line, and [`guest_kernel_cmdline`] composes the same calls
//! for any shape on any host, which is how a recipe's line is measured
//! against the kernel's ceiling in CI instead of in a guest.

use super::control_host::PendingCredentialEntry;
use crate::error::SandboxError;
use crate::spec::{EnvValue, Mount, SandboxSpec};
use proxenos_types::SandboxId;
use std::path::PathBuf;

/// The first per-VM 9p share mux port on the Firecracker tier — one after
/// the inference port (52002). Each `Bind` binds `v.sock_5200{3+i}`.
/// The 52003–52006 range is a documented data-plane decision (invariants.md:
/// bulk file I/O would head-of-line-block control frames — the same
/// justification as egress/inference, and the same no-nonce attribution: the
/// per-(VM, share) listener *is* the share binding). It lives here, beside
/// the token that names it, so the command line builds on every host.
pub(crate) const P9_SHARE_PORT_BASE: u32 = 52003;

/// The maximum number of `Bind` shares per Firecracker sandbox
/// (ports 52003–52006). Each listener takes one connection for the life of
/// the VM: the `trans=fd` client opens exactly one per mount, and the guest
/// mounts a share once. More than this at create is a typed refusal
/// ([`firecracker_mount_tokens`]).
pub(crate) const MAX_P9_SHARES: u32 = 4;

/// The HvSocket port Windows' vp9fs serves Plan9 shares on — the value of
/// `proxenos_hcs::PLAN9_PORT`, which only links on Windows; the assertion
/// below keeps the two in lockstep there.
const HCS_PLAN9_PORT: u32 = 564;
#[cfg(windows)]
const _: () = assert!(HCS_PLAN9_PORT == proxenos_hcs::PLAN9_PORT);

/// The two tokens of the line whose values are not for a log: the one-time
/// control nonce, and the user's literal env (each `proxenos.env.<i>=`). The
/// line is written with these, and [`loggable`] looks for them.
const NONCE_TOKEN: &str = "proxenos.nonce=";
const ENV_TOKEN: &str = "proxenos.env.";

/// Asks a Firecracker guest's relays to send their bytes on the data ports in
/// pieces, with an end that Firecracker cannot swallow (`crate::pieces`). The
/// number is the format's: it goes up with the greeting's when the format changes.
pub(crate) const DATA_PIECES_TOKEN: &str = "proxenos.data_pieces=1";

/// What proxd logs in place of a line [`loggable`] leaves out.
const LEFT_OUT: &str = "(a line that names this sandbox's start values was left out)";

/// A line of a guest's console or of its VMM, as proxd may log it: the line, or
/// [`LEFT_OUT`] if it holds one of the two tokens. The guest kernel prints its
/// command line, and Firecracker logs the request that carries it. The whole line
/// goes, never only its values: a cut or an escaped one would be missed
/// (owed/release-readiness/t9/172). `super::console` calls this for every backend.
pub(crate) fn loggable(line: &str) -> &str {
    if line.contains(NONCE_TOKEN) || line.contains(ENV_TOKEN) {
        LEFT_OUT
    } else {
        line
    }
}

/// Which backend's line to build. The shapes differ in their identity/boot
/// tokens, their mount-token grammar, and whether the in-guest landlock
/// paths ride along (Firecracker only).
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestCmdlineShape {
    Firecracker,
    MacOsVm,
    WindowsVm,
}

impl GuestCmdlineShape {
    /// The longest line this backend may hand its VMM: the kernel's
    /// [`super::KERNEL_COMMAND_LINE_BYTES`], less what the VMM appends, which
    /// on Firecracker grows with a harness image's drive.
    pub fn cmdline_ceiling(self, harness_image: bool) -> usize {
        match self {
            GuestCmdlineShape::Firecracker => {
                let drive = if harness_image {
                    FIRECRACKER_APPENDED_DRIVE_BYTES
                } else {
                    0
                };
                super::KERNEL_COMMAND_LINE_BYTES - FIRECRACKER_APPENDED_CMDLINE_BYTES - drive
            }
            GuestCmdlineShape::MacOsVm | GuestCmdlineShape::WindowsVm => {
                super::KERNEL_COMMAND_LINE_BYTES
            }
        }
    }
}

/// The bytes Firecracker appends to `boot_args` for this backend's device
/// set (a read-only root drive + vsock), measured 2026-09-24 on odin (x86_64,
/// Firecracker v1.16.1) from the guest kernel's own `Command line:` print:
/// ` pci=off root=/dev/vda ro virtio_mmio.device=4K@0xc0001000:5
/// virtio_mmio.device=4K@0xc0002000:6` — 95 bytes. The same on v1.19.0,
/// 2026-12-23.
///
/// Firecracker's command-line buffer holds the same 2,047 bytes as the
/// kernel's, and on overflow it refuses the VM (exit 1)
/// rather than truncating: 1,952 bytes of `boot_args` boot, 1,953 do not.
/// Reserving the 95 here turns that late VMM failure into the same typed
/// create-time refusal every other backend gives. A device added to the VM
/// (a drive, a net interface) appends another `virtio_mmio.device=` token and
/// must be counted: the harness image's drive is, in
/// [`FIRECRACKER_APPENDED_DRIVE_BYTES`].
pub(crate) const FIRECRACKER_APPENDED_CMDLINE_BYTES: usize = 95;

/// What a harness image's drive adds to that, on a sandbox that has one:
/// ` virtio_mmio.device=4K@0xc0003000:7`, 35 bytes. Measured 2026-12-23 on
/// v1.16.2 and v1.19.0: 1,917 bytes of `boot_args` boot, 1,918 do not.
const FIRECRACKER_APPENDED_DRIVE_BYTES: usize = 35;

/// Which per-sandbox data-plane channels are wired. Each one adds env
/// literals; a backend passes what its `create` actually wires.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuestChannels {
    pub egress: bool,
    pub inference: bool,
    pub agent: bool,
}

/// The `proxenos.env.<i>` payloads in cmdline order, plus the credential
/// entries deferred to the post-handshake `CredentialEnv` frame (credentials
/// NEVER touch the command line).
///
/// Order: the spec's literals, then the egress proxy vars, the inference
/// listen address, the agent socket (retain-then-push, so each name appears
/// once), and on Firecracker the landlock paths.
pub(crate) fn guest_env_literals(
    shape: GuestCmdlineShape,
    spec: &SandboxSpec,
    channels: GuestChannels,
) -> Result<(Vec<String>, Vec<PendingCredentialEntry>), SandboxError> {
    let mut literal_env: Vec<String> = Vec::new();
    let mut pending_creds: Vec<PendingCredentialEntry> = Vec::new();
    for entry in &spec.env {
        match &entry.value {
            EnvValue::Literal(v) => {
                // R24: refuse before it can reach a kernel command line.
                super::validate_cmdline_env_literal(&entry.name, v)?;
                literal_env.push(format!("{}={v}", entry.name));
            }
            EnvValue::Credential {
                handle_id,
                operation,
            } => pending_creds.push(PendingCredentialEntry {
                name: entry.name.clone(),
                handle_id: *handle_id,
                operation: operation.clone(),
            }),
        }
    }

    // The proxy env the container tier's `oci_spec` puts in the OCI process
    // env: `PROXENOS_EGRESS_PROXY` addresses the in-guest relay's loopback
    // bind and gates its startup; the `http(s)_proxy` vars are what harness
    // HTTP clients read. Guest-loopback must NEVER route through the relay
    // (the v1.0/7.4 AVF flagship: claude honours `http_proxy` even for
    // 127.0.0.1, and the CONNECT-only proxy answers the brokered request with
    // a bodyless 400), so NO_PROXY is injected, never assumed — both
    // spellings, since clients differ on case.
    if channels.egress {
        literal_env.push(format!(
            "PROXENOS_EGRESS_PROXY={}",
            crate::egress::EGRESS_RELAY_ADDR
        ));
        let proxy_url = format!("http://{}", crate::egress::EGRESS_RELAY_ADDR);
        for key in ["http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY"] {
            literal_env.push(format!("{key}={proxy_url}"));
        }
        for key in ["NO_PROXY", "no_proxy"] {
            literal_env.push(format!("{key}=localhost,127.0.0.1,::1"));
        }
        // Clients that read none of the above (release-readiness F3,
        // measured): Node's built-in `fetch` (corepack) honours the proxy
        // vars, NO_PROXY included, only under NODE_USE_ENV_PROXY=1, and Yarn
        // 4 reads only its own YARN_HTTPS_PROXY. Without them both dial
        // directly and fail as a DNS error in a guest with no network. A
        // recipe that sets either name keeps its own value: one token, theirs.
        for (key, value) in [
            ("NODE_USE_ENV_PROXY", "1".to_string()),
            ("YARN_HTTPS_PROXY", proxy_url.clone()),
        ] {
            if !spec.env.iter().any(|e| e.name == key) {
                literal_env.push(format!("{key}={value}"));
            }
        }
    }
    // `PROXENOS_INFERENCE_LISTEN` gates the entrypoint's pump and names its
    // bind (the `PROXENOS_EGRESS_PROXY` precedent).
    if channels.inference {
        literal_env.push(format!(
            "{}={}",
            crate::inference::INFERENCE_LISTEN_ENV,
            crate::inference::INFERENCE_GUEST_ADDR
        ));
    }
    // gortyn/3.3: `PROXENOS_AGENT_LISTEN` gates the entrypoint's relay arm
    // and names the guest socket it binds; `SSH_AUTH_SOCK` points every exec
    // child at it. Retain-then-push (the container tier's shape) so each
    // name appears exactly once — a caller-supplied `SSH_AUTH_SOCK` was
    // already refused at the daemon door; this is belt-and-braces.
    if channels.agent {
        literal_env.retain(|entry| {
            !entry.starts_with("SSH_AUTH_SOCK=") && !entry.starts_with("PROXENOS_AGENT_LISTEN=")
        });
        literal_env.push(format!(
            "PROXENOS_AGENT_LISTEN={}",
            crate::agent::AGENT_GUEST_SOCKET
        ));
        literal_env.push(format!(
            "SSH_AUTH_SOCK={}",
            crate::agent::AGENT_GUEST_SOCKET
        ));
    }
    // byzantion/8.2: the Firecracker guest runs the FULL in-guest MAC stack
    // (ADR 0023 decision 5), so it arms landlock from these; the AVF and HCS
    // guests leave them unset (the VM boundary is the isolation there).
    if shape == GuestCmdlineShape::Firecracker {
        literal_env.extend(landlock_env_tokens(spec));
    }
    Ok((literal_env, pending_creds))
}

/// The two `PROXENOS_LANDLOCK_{RO,RW}_PATHS` env entries (as
/// `NAME=colon:joined:paths` literals) the guest entrypoint reads to arm
/// its in-guest landlock ruleset (byzantion/8.2, ADR 0023 decision 5): the
/// RO surface is the rootfs `/` (the RO ext4 rootdisk is `EROFS`); the RW
/// surfaces are the tmpfs mounts and (byzantion/9.3) the writable-`Bind`
/// 9p-share mountpoints.
///
/// This deliberately does NOT reuse the container tier's
/// `landlock::compute_paths`: that helper pushes `/run/proxenos` into the
/// RW set for `Mount::DaemonSocket` / `Mount::InferenceSocket`, because on
/// the container tier those are realized as real bind-mounts that CREATE
/// the directory. On the micro-VM tier they are vsock channels, NOT
/// filesystem mounts. Every path emitted here is one the FC guest actually
/// has at landlock time — a grant on a path the guest lacks would make the
/// entrypoint's `PathFd::new` fail FATALLY (`exit 64`): `/` is the rootfs,
/// each tmpfs is mounted (at a pre-baked guest mountpoint) before the
/// landlock pass runs, and (gortyn/3.3) `/run/proxenos` is the guest run
/// dir every VM sandbox gets as this backend's OWN tmpfs (the
/// `proxenos.tmpfs.<i>` token `create()` synthesizes, mounted over the
/// rootdisk's baked empty dir). It is RW for PID 1 — the RW rights are
/// `AccessFs::from_all` less the two device-node rights — because the
/// entrypoint must `bind(2)` the agent socket there (`MAKE_SOCK`) and write
/// the delivered SSH client files (`MAKE_REG`, `WRITE_FILE`, the
/// temp+rename). Unconditional, like the tmpfs itself. `/tmp` follows on
/// the same terms (the backend's own tmpfs, [`GUEST_TMP_DIR`]) unless a
/// spec mount is at or under `/tmp` ([`mounts_at_or_under_guest_tmp`]), in
/// which case each such mount's entry names its own path.
///
/// RO is always non-empty (`/`), so the entrypoint's env-gated landlock pass
/// always arms. The AVF/HCS backends emit neither var, keeping their
/// VM-boundary-only posture.
pub(crate) fn landlock_env_tokens(spec: &SandboxSpec) -> [String; 2] {
    let ro = [PathBuf::from("/")];
    let mut rw: Vec<PathBuf> = spec
        .mounts
        .iter()
        .filter_map(|m| match m {
            Mount::Tmpfs { guest, .. } => Some(guest.clone()),
            // byzantion/9.3: a writable Bind mounts a 9p share at `guest`;
            // its mountpoint joins the RW set so the in-guest landlock pass
            // admits writes. A read-only Bind stays under the RO `/`.
            // DaemonSocket / InferenceSocket / AgentSocket are vsock
            // channels, not filesystem mounts.
            Mount::Bind {
                guest,
                readonly: false,
                ..
            } => Some(guest.clone()),
            // release-readiness harness image: the image's ext4 mountpoint
            // joins the RW set like the tmpfs mounts.
            Mount::HarnessImage { guest, .. } => Some(guest.clone()),
            _ => None,
        })
        .collect();
    rw.push(PathBuf::from(super::GUEST_RUN_DIR));
    if !mounts_at_or_under_guest_tmp(&spec.mounts) {
        rw.push(PathBuf::from(GUEST_TMP_DIR));
    }
    let join = |paths: &[PathBuf]| {
        paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(":")
    };
    [
        format!("PROXENOS_LANDLOCK_RO_PATHS={}", join(&ro)),
        format!("PROXENOS_LANDLOCK_RW_PATHS={}", join(&rw)),
    ]
}

/// The Firecracker guest's `/tmp`. The rootdisk is read-only (`EROFS`), so
/// without a tmpfs here nothing in the guest can create a file or socket in
/// `/tmp` — tmux's server socket (`sandbox attach --tmux`) among them. The
/// container tier mounts a `/tmp` tmpfs in its OCI spec; this is that
/// tmpfs on this tier, mounted by the same pre-MAC prelude as the run dir.
/// The AVF and HCS guests do not get one (AVF's tmux socket lives in its
/// writable `/run`).
pub(crate) const GUEST_TMP_DIR: &str = "/tmp";

/// The `/tmp` tmpfs's `size=` on both Linux tiers (this tier's prelude
/// token, the container tier's OCI mount): half the sandbox's memory,
/// which is what the kernel gives an unsized tmpfs, with a 1 MiB floor
/// (`size=0` would mean unlimited). Stated rather than assumed: here the
/// guest's RAM bounds it, on the container tier the memory cgroup does,
/// and there tmpfs pages outlive an OOM kill until destroy, so half the
/// limit is all `/tmp` can hold onto. Allocated lazily, like every tmpfs.
pub(crate) fn guest_tmp_tmpfs_bytes(memory_bytes: u64) -> u64 {
    (memory_bytes / 2).max(1 << 20)
}

/// Whether a spec mount (a tmpfs, or a Bind of either mode) is at or under
/// `/tmp`. Then the platform's `/tmp` stays out of the landlock RW set on
/// both Linux tiers: a `/tmp` rule would cover every mount beneath it
/// (landlock rules are a union down the hierarchy), and each of those
/// names its own path instead. On this tier the backend's `/tmp` tmpfs is
/// not added either: mounted after the spec's mounts, it would hide them.
///
/// Lexical, by path component (`/tmpdata` is not under `/tmp`). It does
/// not fold `..`: it relies on the create doors' guest-path validation
/// refusing a path not in normal form, so `/etc/../tmp` never gets here.
pub(crate) fn mounts_at_or_under_guest_tmp(mounts: &[Mount]) -> bool {
    mounts.iter().any(|m| match m {
        Mount::Tmpfs { guest, .. }
        | Mount::Bind { guest, .. }
        | Mount::HarnessImage { guest, .. } => guest.starts_with(GUEST_TMP_DIR),
        _ => false,
    })
}

/// A `Bind` the Firecracker tier serves as a 9p share: its share index (the
/// port offset and the `proxenos_share_<i>` aname), its host root, and whether
/// it is read-only.
pub(crate) type P9Share = (usize, PathBuf, bool);

/// The Firecracker mount tokens, in `spec.mounts` order, and the `Bind`s to
/// serve as 9p shares.
///
/// A Bind is `proxenos.mount9p.<i>=<port>:proxenos_share_<i>:<guest>:<ro|rw>`
/// (what keeps a read-only one from being changed is the server's side,
/// `fc_shares`), a tmpfs `proxenos.tmpfs.<n>=<guest>:<size>`; the channel directives emit
/// nothing. The guest run dir's tmpfs token comes after the spec's (gortyn/3.3:
/// platform plumbing, never recipe content), then the guest `/tmp` tmpfs
/// ([`GUEST_TMP_DIR`]) unless a spec mount is at or under `/tmp`
/// ([`mounts_at_or_under_guest_tmp`]). Refuses, typed, more than
/// [`MAX_P9_SHARES`] shares, and any share when `landlock_for_shares` is
/// false — the per-thread landlock restriction
/// confines every open the share server makes, so a host that cannot arm it
/// is refused rather than served unconfined.
///
/// A `HarnessImage` becomes `proxenos.disk.0=<dev>:<guest>:<old|new:…>`
/// (release-readiness harness image) from `image`, the format decision the
/// backend made while it opened and locked the file: `Some(None)` = adopt,
/// `Some(Some(f))` = format with `f`. A spec image with no `image` is a
/// caller bug, refused typed.
pub(crate) fn firecracker_mount_tokens(
    mounts: &[Mount],
    memory_bytes: u64,
    landlock_for_shares: bool,
    image: Option<Option<&super::harness_image::ImageFormat>>,
) -> Result<(Vec<String>, Vec<P9Share>), SandboxError> {
    let mut mount_tokens: Vec<String> = Vec::new();
    let mut tmpfs_n = 0usize;
    let mut images = 0usize;
    let mut p9_shares: Vec<P9Share> = Vec::new();
    for m in mounts {
        match m {
            Mount::Bind {
                host,
                guest,
                readonly,
            } => {
                let index = p9_shares.len();
                if index >= MAX_P9_SHARES as usize {
                    return Err(SandboxError::FeatureUnsupported(format!(
                        "too many Bind shares for the Linux micro-VM 9p tier: the \
                         maximum is {MAX_P9_SHARES} per sandbox (ports 52003–52006)"
                    )));
                }
                if !landlock_for_shares {
                    return Err(SandboxError::FeatureUnsupported(
                        "host Bind shares require a working Landlock LSM on the \
                         Linux micro-VM tier: the daemon's 9p share server relies on a \
                         per-thread landlock restriction for filesystem confinement, so a \
                         host without it is refused rather than served unconfined. \
                         landlock_create_ruleset(2) failed on this host — the LSM is \
                         compiled out, absent from the boot `lsm=` list, or blocked by an \
                         outer sandbox's seccomp filter. Run `proxenos-doctor` for the \
                         specific cause."
                            .to_string(),
                    ));
                }
                let port = P9_SHARE_PORT_BASE + index as u32;
                mount_tokens.push(format!(
                    "proxenos.mount9p.{index}={port}:proxenos_share_{index}:{}:{}",
                    guest.display(),
                    if *readonly { "ro" } else { "rw" },
                ));
                p9_shares.push((index, host.clone(), *readonly));
            }
            Mount::Tmpfs { guest, size_bytes } => {
                mount_tokens.push(format!(
                    "proxenos.tmpfs.{tmpfs_n}={}:{size_bytes}",
                    guest.display(),
                ));
                tmpfs_n += 1;
            }
            Mount::HarnessImage { guest, .. } => {
                // ONE image per sandbox: the backend opens, locks and attaches
                // exactly one second drive.
                let (Some(format), 0) = (image, images) else {
                    return Err(SandboxError::InvalidSpec(
                        "a Firecracker sandbox attaches exactly one harness image, opened \
                         and locked before its token"
                            .into(),
                    ));
                };
                mount_tokens.push(super::harness_image::disk_token(
                    0,
                    super::harness_image::FIRECRACKER_ATTACH.guest_device(),
                    guest,
                    format,
                ));
                images += 1;
            }
            Mount::DaemonSocket | Mount::InferenceSocket | Mount::AgentSocket { .. } => {}
        }
    }
    mount_tokens.push(super::guest_run_dir_tmpfs_token(tmpfs_n));
    if !mounts_at_or_under_guest_tmp(mounts) {
        mount_tokens.push(format!(
            "proxenos.tmpfs.{}={GUEST_TMP_DIR}:{}",
            tmpfs_n + 1,
            guest_tmp_tmpfs_bytes(memory_bytes)
        ));
    }
    Ok((mount_tokens, p9_shares))
}

/// A spec [`Mount::Bind`] resolved into a `proxenos-avf` virtio-fs share:
/// the host directory `host` is exposed to the guest under the
/// virtio-fs `tag`, which the guest entrypoint mounts at the bind's
/// guest path (`mount -t virtiofs <tag> <guest>`; see
/// `proxenos-agent-entrypoint::mount_shares_from_cmdline`). `readonly`
/// flows through to `SharedDirectory`, which rejects guest writes
/// host-side. Built in `create()` (so the matching `proxenos.mount.<i>`
/// cmdline token can be emitted) and consumed by `build_vm_config`
/// (which materializes the AVF device).
// Read only by the AVF backend's `build_vm_config`; built everywhere so any
// host can measure the AVF line.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) struct VirtioShare {
    pub(crate) tag: String,
    pub(crate) readonly: bool,
}

/// The AVF mount tokens, in `spec.mounts` order, and the virtio-fs shares
/// `build_vm_config` materializes for the same tags (the tag↔token pairing is
/// load-bearing: the guest mounts by tag).
///
/// A Bind is `proxenos.mount.<i>=proxenos_mount_<i>:<guest>:<ro|rw>` — RO
/// comes from the host share (`EROFS`), so both modes are admitted — and a
/// tmpfs `proxenos.tmpfs.<n>=<guest>:<size>`. `DaemonSocket` is skipped: the
/// guest reaches the daemon over vsock, and the host socket is NEVER exposed
/// inside a sandbox (ADR 0007 D1); the inference and agent directives gate
/// vsock listeners, not mounts. The guest run dir's tmpfs token comes last.
///
/// A `HarnessImage` (the AVF build of the release-readiness harness image,
/// off behind [`crate::spec::AVF_HARNESS_IMAGE`]) becomes
/// `proxenos.disk.0=/dev/vdb:<guest>:<old|new:…>` from `image`, the format
/// decision the backend's lock pre-check made, exactly as on Firecracker:
/// the image is the second virtio-blk device after the read-only root's
/// `/dev/vda`. A spec image with no `image` is a caller bug, refused typed.
pub(crate) fn macos_vm_mount_tokens(
    mounts: &[Mount],
    image: Option<Option<&super::harness_image::ImageFormat>>,
) -> Result<(Vec<String>, Vec<VirtioShare>), SandboxError> {
    let mut shares: Vec<VirtioShare> = Vec::new();
    let mut mount_tokens: Vec<String> = Vec::new();
    let mut tmpfs_n = 0usize;
    let mut images = 0usize;
    for m in mounts {
        match m {
            Mount::Bind {
                guest, readonly, ..
            } => {
                let tag = format!("proxenos_mount_{}", shares.len());
                mount_tokens.push(format!(
                    "proxenos.mount.{}={tag}:{}:{}",
                    shares.len(),
                    guest.display(),
                    if *readonly { "ro" } else { "rw" }
                ));
                shares.push(VirtioShare {
                    tag,
                    readonly: *readonly,
                });
            }
            Mount::Tmpfs { guest, size_bytes } => {
                mount_tokens.push(format!(
                    "proxenos.tmpfs.{tmpfs_n}={}:{size_bytes}",
                    guest.display(),
                ));
                tmpfs_n += 1;
            }
            Mount::HarnessImage { guest, .. } => {
                // ONE image per sandbox: the backend pre-checks and attaches
                // exactly one second block device.
                let (Some(format), 0) = (image, images) else {
                    return Err(SandboxError::InvalidSpec(
                        "an AVF sandbox attaches exactly one harness image, checked and \
                         lock-tested before its token"
                            .into(),
                    ));
                };
                mount_tokens.push(super::harness_image::disk_token(
                    0,
                    super::harness_image::AVF_IMAGE_DEVICE,
                    guest,
                    format,
                ));
                images += 1;
            }
            Mount::DaemonSocket | Mount::InferenceSocket | Mount::AgentSocket { .. } => {}
        }
    }
    mount_tokens.push(super::guest_run_dir_tmpfs_token(tmpfs_n));
    Ok((mount_tokens, shares))
}

/// The assembled line: the shape's identity/boot tokens, then
/// `proxenos.env.<i>=<literal>` per env literal, then the mount tokens —
/// refused, typed, if the kernel would not keep all of it once the VMM has
/// appended its own tokens ([`GuestCmdlineShape::cmdline_ceiling`], which
/// `harness_image` lowers: whether the VM gets that drive). The mount tokens are
/// LAST on every shape, so they are what a truncating kernel drops first.
///
/// Literal env rides as NAMESPACED `proxenos.env.<i>` tokens: a raw
/// `NAME=value` on the cmdline is consumed by the guest's boot and never
/// reaches PID 1 (found at v1.0/4.7); `proxenos.*` tokens survive in
/// `/proc/cmdline`, where the entrypoint applies them before any exec.
pub(crate) fn assemble_guest_cmdline(
    shape: GuestCmdlineShape,
    sandbox_id: SandboxId,
    nonce_hex: &str,
    pids_max: Option<u32>,
    literal_env: &[String],
    mount_tokens: &[String],
    harness_image: bool,
) -> Result<String, SandboxError> {
    let mut cmdline = match shape {
        // Firecracker's serial console + the microVM boot flags the spike
        // validated (`reboot=k panic=1 pci=off`). `proxenos.seccomp=allowlist`
        // (byzantion/8.2) tells the entrypoint to arm the full in-guest MAC
        // stack — there is no OCI runtime inside the VM to do it (ADR 0023
        // decision 5); only this shape emits it, and only it asks for pieces on
        // the data ports ([`DATA_PIECES_TOKEN`]).
        GuestCmdlineShape::Firecracker => format!(
            "proxenos.sandbox_id={sandbox_id} {NONCE_TOKEN}{nonce_hex} \
             proxenos.transport=vsock proxenos.seccomp=allowlist {DATA_PIECES_TOKEN} console=ttyS0 \
             reboot=k panic=1 pci=off root=/dev/vda ro init=/sbin/proxenos-init",
        ),
        // `proxenos.transport=vsock` tells the entrypoint to dial the daemon
        // over AF_VSOCK (CID 2, port 52000). `init=/sbin/proxenos-init` is a
        // trampoline that modprobes vsock + vmw_vsock_virtio_transport,
        // which Debian's cloud-arm64 kernel ships as modules but does not
        // auto-load.
        GuestCmdlineShape::MacOsVm => format!(
            "proxenos.sandbox_id={sandbox_id} {NONCE_TOKEN}{nonce_hex} \
             proxenos.transport=vsock console=hvc0 root=/dev/vda ro \
             init=/sbin/proxenos-init",
        ),
        // `console=ttyS0` pairs with the COM0 named pipe (AVF uses virtio
        // `hvc0`); `proxenos.transport=hvsock` lets the entrypoint branch on
        // platform, though `hv_sock` still presents the AF_VSOCK ABI. The
        // guest mounts the read-only SCSI VHDX rootdisk and execs
        // proxenos-init directly (byzantion/9.9); `rootwait` covers the
        // storvsc async probe.
        GuestCmdlineShape::WindowsVm => format!(
            "console=ttyS0 proxenos.sandbox_id={sandbox_id} {NONCE_TOKEN}{nonce_hex} \
             proxenos.transport=hvsock root=/dev/sda ro rootwait init=/sbin/proxenos-init",
        ),
    };
    // future/0195: the spec's `pids_max`, which the guest's PID 1 applies as
    // a `pids` cgroup around every exec. An internal carrier between this
    // proxd and the guest image built into it (an older guest ignores it, a
    // guest without it applies no limit), so it is no cross-release promise.
    // In the identity prefix, ahead of every `proxenos.env.<i>`. The HCS
    // guest is not wired yet (its arm rides the Windows-parity follow-up),
    // so that shape carries nothing.
    if let Some(n) = pids_max
        && shape != GuestCmdlineShape::WindowsVm
    {
        cmdline.push_str(&format!(" proxenos.pids_max={n}"));
    }
    for (i, lit) in literal_env.iter().enumerate() {
        cmdline.push(' ');
        cmdline.push_str(&format!("{ENV_TOKEN}{i}={lit}"));
    }
    for tok in mount_tokens {
        cmdline.push(' ');
        cmdline.push_str(tok);
    }
    super::check_kernel_cmdline_budget(&cmdline, shape.cmdline_ceiling(harness_image))?;
    Ok(cmdline)
}

/// The command line `shape`'s `create` would build for `spec` with
/// `channels` wired — the same three calls, with a fixed-width placeholder
/// sandbox id and nonce (the real ones are a UUID and 32 random bytes in
/// hex, so the length is exact). Applies the shared path, env-literal, mount
/// serialization and line-budget checks. The run-dir guard, channel
/// availability and live VMM validation remain outside this measurement
/// helper.
///
/// For measurement: the seeded-recipe fit test builds each recipe's line
/// with this, so a recipe that crosses the kernel's ceiling fails CI rather
/// than booting a guest without its mounts. Not an API.
#[doc(hidden)]
pub fn guest_kernel_cmdline(
    shape: GuestCmdlineShape,
    spec: &SandboxSpec,
    channels: GuestChannels,
) -> Result<String, SandboxError> {
    super::validate_guest_mount_paths(&spec.mounts)?;
    let (literal_env, _) = guest_env_literals(shape, spec, channels)?;
    // A harness image measured in its longest form, `new` (the two UUIDs'
    // length does not depend on their value).
    let longest = super::harness_image::ImageFormat {
        fs_uuid: uuid::Uuid::nil(),
        hash_seed: uuid::Uuid::nil(),
    };
    let mount_tokens = match shape {
        GuestCmdlineShape::Firecracker => {
            firecracker_mount_tokens(
                &spec.mounts,
                spec.limits.memory_bytes,
                true,
                Some(Some(&longest)),
            )?
            .0
        }
        GuestCmdlineShape::MacOsVm => macos_vm_mount_tokens(&spec.mounts, Some(Some(&longest)))?.0,
        GuestCmdlineShape::WindowsVm => {
            crate::codec::translate_windows_mounts(
                &spec.mounts,
                HCS_PLAN9_PORT,
                Some(Some(&longest)),
            )?
            .0
        }
    };
    assemble_guest_cmdline(
        shape,
        SandboxId(uuid::Uuid::max()),
        &"ff".repeat(32),
        spec.limits.pids_max,
        &literal_env,
        &mount_tokens,
        spec.mounts
            .iter()
            .any(|mount| matches!(mount, Mount::HarnessImage { .. })),
    )
}

/// What the console tests of the three backends share: the lines they feed, and
/// this thread's log.
#[cfg(test)]
pub(crate) mod console_rig {
    use std::sync::{Arc, Mutex};

    /// A guest kernel's print of a start line, with made-up values.
    pub(crate) const START_LINE: &str = "[    0.000000] Command line: \
        proxenos.sandbox_id=00000000-0000-0000-0000-000000000000 \
        proxenos.nonce=0000example0000 proxenos.transport=vsock \
        proxenos.env.0=EXAMPLE_NAME=example-value root=/dev/vda ro";
    pub(crate) const PLAIN_LINE: &str = "[    0.100000] Run /sbin/proxenos-init as init process";

    /// A console with a start line, a line that is not UTF-8, one that is too long
    /// to log, and a plain line after them.
    pub(crate) fn console() -> Vec<u8> {
        let long = "x".repeat(20_000);
        let mut bytes = format!("{START_LINE}\r\none ").into_bytes();
        bytes.push(0xff);
        bytes.extend(format!(" byte\r\n{long}\r\n{PLAIN_LINE}\r\n").into_bytes());
        bytes
    }

    #[derive(Clone, Default)]
    pub(crate) struct Log(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Log {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Log {
        /// This thread's log at INFO, until the guard drops.
        pub(crate) fn of_this_thread() -> (Self, tracing::subscriber::DefaultGuard) {
            let log = Self::default();
            let writer = log.clone();
            let guard = tracing::subscriber::set_default(
                tracing_subscriber::fmt()
                    .with_max_level(tracing::Level::INFO)
                    .with_ansi(false)
                    .with_writer(move || writer.clone())
                    .finish(),
            );
            (log, guard)
        }

        pub(crate) fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }

        /// The log holds `consoles` times what is to be logged of [`console`],
        /// `start_lines` notices for start lines, and no value of one.
        #[track_caller]
        pub(crate) fn assert_holds(&self, start_lines: usize, consoles: usize) {
            let text = self.text();
            for value in ["0000example0000", "example-value"] {
                assert!(!text.contains(value), "{value:?} is in the log:\n{text}");
            }
            assert_eq!(text.matches(super::LEFT_OUT).count(), start_lines, "{text}");
            for line in [
                "not UTF-8 was left out",
                "over 16 KiB was left out",
                PLAIN_LINE,
            ] {
                assert_eq!(text.matches(line).count(), consoles, "{line:?} in\n{text}");
            }
            for part in ["xxx", "one ", " byte"] {
                assert!(!text.contains(part), "{part:?} is in the log:\n{text}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{EnvEntry, NetworkingMode, ResourceLimits, SandboxKindRequest, WasiFeatures};
    use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
    use std::time::Duration;

    /// The AVF build of the harness image: the image rides one
    /// `proxenos.disk.0` token on `/dev/vdb` (the second virtio-blk device),
    /// carrying the pre-check's format decision; no virtio-fs share is made
    /// for it; a second image, or one with no decision, is refused typed.
    #[test]
    fn macos_harness_image_is_one_disk_token_on_vdb() {
        let image = Mount::HarnessImage {
            image: "/c/rid/harness_image".into(),
            guest: "/harness".into(),
        };
        let format = super::super::harness_image::ImageFormat {
            fs_uuid: uuid::Uuid::from_u128(1),
            hash_seed: uuid::Uuid::from_u128(2),
        };
        let (tokens, shares) =
            macos_vm_mount_tokens(std::slice::from_ref(&image), Some(None)).unwrap();
        assert!(shares.is_empty(), "the image is no virtio-fs share");
        assert_eq!(tokens[0], "proxenos.disk.0=/dev/vdb:/harness:old");
        let (tokens, _) =
            macos_vm_mount_tokens(std::slice::from_ref(&image), Some(Some(&format))).unwrap();
        assert!(
            tokens[0].starts_with("proxenos.disk.0=/dev/vdb:/harness:new:"),
            "{}",
            tokens[0]
        );
        assert!(matches!(
            macos_vm_mount_tokens(std::slice::from_ref(&image), None),
            Err(SandboxError::InvalidSpec(_))
        ));
        assert!(matches!(
            macos_vm_mount_tokens(&[image.clone(), image], Some(None)),
            Err(SandboxError::InvalidSpec(_))
        ));
    }

    /// The spec `recipe_launch` built for the seeded `claude-code` shape with
    /// `ANTHROPIC_MODEL=m`, both role paths supplied (the AVF realization).
    fn brokered_claude_code_spec() -> SandboxSpec {
        let env = [
            ("ANTHROPIC_BASE_URL", "http://127.0.0.1:52002"),
            ("ANTHROPIC_API_KEY", "proxenos-keyless-local"),
            ("ANTHROPIC_MODEL", "m"),
            ("HOME", "/harness"),
            ("TMPDIR", "/harness"),
            ("npm_config_prefix", "/harness/.npm-global"),
            (
                "PATH",
                "/harness/.npm-global/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
            ),
        ];
        SandboxSpec {
            kind_requested: SandboxKindRequest::NativeVm,
            limits: ResourceLimits {
                memory_bytes: 4 << 30,
                cpu_millicores: 2000,
                pids_max: Some(4096),
                wall_time: Duration::from_secs(4 * 60 * 60),
                wasm_fuel: None,
                wasm_epoch_deadline_ms: None,
            },
            mounts: vec![
                Mount::Bind {
                    host: "/tmp/ws".into(),
                    guest: "/workspace".into(),
                    readonly: false,
                },
                Mount::Bind {
                    host: "/tmp/h".into(),
                    guest: "/harness".into(),
                    readonly: false,
                },
                Mount::DaemonSocket,
                Mount::InferenceSocket,
            ],
            env: env
                .into_iter()
                .map(|(name, value)| EnvEntry {
                    name: name.into(),
                    value: EnvValue::Literal(value.into()),
                })
                .collect(),
            networking: NetworkingMode::DnsAllowList(
                NetworkPolicy::new(
                    vec![
                        AllowedDestination::new(
                            DnsHostPattern::parse("registry.npmjs.org").unwrap(),
                            vec![443],
                            vec![Protocol::Https],
                        )
                        .unwrap(),
                    ],
                    false,
                    false,
                    None,
                )
                .unwrap(),
            ),
            wasm_module: None,
            wasi_features: WasiFeatures {
                preopened_dirs: Vec::new(),
                env_vars: Vec::new(),
                allow_wasi_threads: false,
                allow_network: false,
                daemon_host_functions: false,
            },
            label: String::new(),
            name_hint: String::new(),
            recipe_id: String::new(),
            recipe_content_hash: String::new(),
        }
    }

    const EGRESS_AND_INFERENCE: GuestChannels = GuestChannels {
        egress: true,
        inference: true,
        agent: false,
    };

    /// owed/release-readiness/t9/172: the line each backend boots with is not
    /// loggable, in any form a console or a VMM shows it: whole, cut inside a value,
    /// quoted in a request. A line with neither token is logged as it is.
    #[test]
    fn a_line_with_the_nonce_or_an_env_value_is_left_out_of_the_log() {
        let mut spec = brokered_claude_code_spec();
        spec.env.insert(
            0,
            EnvEntry {
                name: "EXAMPLE_NAME".into(),
                value: EnvValue::Literal("example-value".into()),
            },
        );
        for shape in [
            GuestCmdlineShape::Firecracker,
            GuestCmdlineShape::MacOsVm,
            GuestCmdlineShape::WindowsVm,
        ] {
            let line = guest_kernel_cmdline(shape, &spec, EGRESS_AND_INFERENCE).unwrap();
            let value = line
                .find("example-value")
                .expect("the value rides the line");
            let nonce = line.find(&"ff".repeat(32)).expect("so does the nonce");
            let env = line.find(ENV_TOKEN).unwrap();
            for (form, shown) in [
                ("whole", format!("[    0.000000] Command line: {line}")),
                ("cut in the value", line[..value + 7].to_string()),
                ("cut in the nonce", line[..nonce + 7].to_string()),
                ("the env part alone", line[env..].to_string()),
                (
                    "in a request",
                    format!("body {:?}", format!("{{\"boot_args\":{line:?}}}")),
                ),
            ] {
                assert_eq!(loggable(&shown), LEFT_OUT, "{shape:?}, {form}: {shown}");
            }
        }
        for plain in [
            console_rig::PLAIN_LINE,
            "",
            "proxenos-agent-entrypoint: env setup failed",
            "proxenos.transport=vsock proxenos.pids_max=4096",
        ] {
            assert_eq!(loggable(plain), plain);
        }
    }

    /// future/0195: the spec's `pids_max` rides as ONE `proxenos.pids_max`
    /// token in the identity prefix, ahead of every `proxenos.env.<i>`, on
    /// the two shapes whose guest applies it; the HCS shape and an absent
    /// limit carry none.
    #[test]
    fn the_pids_limit_rides_the_firecracker_and_macos_lines_only() {
        let mut spec = brokered_claude_code_spec();
        for shape in [GuestCmdlineShape::Firecracker, GuestCmdlineShape::MacOsVm] {
            let line = guest_kernel_cmdline(shape, &spec, EGRESS_AND_INFERENCE).unwrap();
            let toks: Vec<&str> = line.split_whitespace().collect();
            let at = toks.iter().position(|t| *t == "proxenos.pids_max=4096");
            let first_env = toks.iter().position(|t| t.starts_with("proxenos.env."));
            assert!(
                at.is_some_and(|a| first_env.is_some_and(|e| a < e)),
                "{shape:?}: want the token before the env literals in {line:?}"
            );
            assert_eq!(
                toks.iter()
                    .filter(|t| t.starts_with("proxenos.pids_max="))
                    .count(),
                1,
                "{shape:?}: exactly one pids token"
            );
        }
        let windows = guest_kernel_cmdline(
            GuestCmdlineShape::WindowsVm,
            &spec,
            GuestChannels::default(),
        )
        .unwrap();
        assert!(!windows.contains("proxenos.pids_max"), "{windows:?}");
        spec.limits.pids_max = None;
        for shape in [GuestCmdlineShape::Firecracker, GuestCmdlineShape::MacOsVm] {
            let line = guest_kernel_cmdline(shape, &spec, EGRESS_AND_INFERENCE).unwrap();
            assert!(!line.contains("proxenos.pids_max"), "{shape:?}: {line:?}");
        }
    }

    /// The AVF line is the 2026-10-13 line a live guest booted with, one field
    /// remapped (the run-dir tmpfs size, below): the
    /// `/proc/cmdline` of the seeded `claude-code` recipe on thor
    /// (2026-10-13, 1,250 bytes with future/0195's `proxenos.pids_max=4096`,
    /// printed by
    /// `live_macos_recipe_launch_seeded_claude_code_install`), with its random
    /// sandbox id and nonce swapped for the placeholders and the launch's
    /// routing alias for the fixture's model.
    #[test]
    fn the_macos_vm_line_is_the_one_a_live_guest_booted() {
        let booted = "proxenos.sandbox_id=c8e46df6-72c5-4219-ab41-508a7e2e3a77 proxenos.nonce=83e36b1912af6f95ca2d346bca0fcd257e38b0b14b003a270dbf9a7a167572cd proxenos.transport=vsock console=hvc0 root=/dev/vda ro init=/sbin/proxenos-init proxenos.pids_max=4096 proxenos.env.0=ANTHROPIC_BASE_URL=http://127.0.0.1:52002 proxenos.env.1=ANTHROPIC_API_KEY=proxenos-keyless-local proxenos.env.2=ANTHROPIC_MODEL=proxenos/default proxenos.env.3=HOME=/harness proxenos.env.4=TMPDIR=/harness proxenos.env.5=npm_config_prefix=/harness/.npm-global proxenos.env.6=PATH=/harness/.npm-global/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin proxenos.env.7=PROXENOS_EGRESS_PROXY=127.0.0.2:3128 proxenos.env.8=http_proxy=http://127.0.0.2:3128 proxenos.env.9=https_proxy=http://127.0.0.2:3128 proxenos.env.10=HTTP_PROXY=http://127.0.0.2:3128 proxenos.env.11=HTTPS_PROXY=http://127.0.0.2:3128 proxenos.env.12=NO_PROXY=localhost,127.0.0.1,::1 proxenos.env.13=no_proxy=localhost,127.0.0.1,::1 proxenos.env.14=NODE_USE_ENV_PROXY=1 proxenos.env.15=YARN_HTTPS_PROXY=http://127.0.0.2:3128 proxenos.env.16=PROXENOS_INFERENCE_LISTEN=127.0.0.1:52002 proxenos.mount.0=proxenos_mount_0:/workspace:rw proxenos.mount.1=proxenos_mount_1:/harness:rw proxenos.tmpfs.0=/run/proxenos:16793600";
        assert_eq!(booted.len(), 1250);
        let observed = booted
            .replace(
                "c8e46df6-72c5-4219-ab41-508a7e2e3a77",
                &uuid::Uuid::max().to_string(),
            )
            .replace(
                "83e36b1912af6f95ca2d346bca0fcd257e38b0b14b003a270dbf9a7a167572cd",
                &"ff".repeat(32),
            )
            .replace("ANTHROPIC_MODEL=proxenos/default", "ANTHROPIC_MODEL=m")
            // The one field that moved since this boot: the run-dir tmpfs grew
            // by the egress refusal notice's two page-rounded copies
            // (`future/0214`: 16,793,600 + 2 × 36,864 B), and by a page for
            // each of them with the 17th refusal reason (`future/0165`: 2 ×
            // 40,960 B), and then by the SSH refusal notice's largest file in
            // place of one page, twice (`future/0214`: 2 × 270,336 B for 2 ×
            // 4,096 B). Spelled as a LITERAL, never the constant, so a wrong
            // constant still fails here. Live AVF guests have booted with the
            // first of these sizes (`gate.sh avf`, 2026-11-04, the batch of
            // panoptest run 20261104-235117Z-7283-000000) and with this last
            // one (`gate.sh avf`, 2026-12-27), but no full line has been
            // re-captured from a boot; that re-capture is owed
            // (owed/release-readiness/t13/55).
            .replace("/run/proxenos:16793600", "/run/proxenos:17408000");
        let built = guest_kernel_cmdline(
            GuestCmdlineShape::MacOsVm,
            &brokered_claude_code_spec(),
            EGRESS_AND_INFERENCE,
        )
        .expect("the seeded shape fits");
        assert_eq!(built, observed);
    }

    /// The two client proxy vars are the recipe's when it sets them: its
    /// value, one token, never a second one appended.
    #[test]
    fn a_recipe_set_client_proxy_var_wins_with_one_token() {
        let mut spec = brokered_claude_code_spec();
        for (name, value) in [
            ("NODE_USE_ENV_PROXY", "0"),
            ("YARN_HTTPS_PROXY", "http://x:1"),
        ] {
            spec.env.push(EnvEntry {
                name: name.into(),
                value: EnvValue::Literal(value.into()),
            });
        }
        let line =
            guest_kernel_cmdline(GuestCmdlineShape::MacOsVm, &spec, EGRESS_AND_INFERENCE).unwrap();
        for (name, value) in [
            ("NODE_USE_ENV_PROXY", "0"),
            ("YARN_HTTPS_PROXY", "http://x:1"),
        ] {
            let tokens: Vec<&str> = line
                .split(' ')
                .filter(|t| t.contains(&format!("={name}=")))
                .collect();
            assert_eq!(tokens.len(), 1, "{name}: {tokens:?}");
            assert!(
                tokens[0].ends_with(&format!("={name}={value}")),
                "{tokens:?}"
            );
        }
    }

    /// The shapes differ where their backends differ, and the mount tokens are
    /// last on every one (they are what a truncating kernel drops first).
    #[test]
    fn each_shape_carries_its_own_boot_tokens_and_mounts_last() {
        let spec = brokered_claude_code_spec();
        let fc = guest_kernel_cmdline(GuestCmdlineShape::Firecracker, &spec, EGRESS_AND_INFERENCE)
            .unwrap();
        assert!(fc.contains(" proxenos.seccomp=allowlist "));
        assert!(fc.contains(" proxenos.data_pieces=1 "));
        assert!(fc.contains("PROXENOS_LANDLOCK_RW_PATHS=/workspace:/harness:/run/proxenos:/tmp"));
        assert!(fc.ends_with(&format!(
            "proxenos.mount9p.0=52003:proxenos_share_0:/workspace:rw \
             proxenos.mount9p.1=52004:proxenos_share_1:/harness:rw \
             proxenos.tmpfs.0=/run/proxenos:17408000 \
             proxenos.tmpfs.1=/tmp:{}",
            guest_tmp_tmpfs_bytes(spec.limits.memory_bytes)
        )));

        let win = guest_kernel_cmdline(GuestCmdlineShape::WindowsVm, &spec, EGRESS_AND_INFERENCE)
            .unwrap();
        assert!(win.starts_with("console=ttyS0 proxenos.sandbox_id="));
        assert!(!win.contains("LANDLOCK") && !win.contains("/run/proxenos"));
        assert!(!win.contains("data_pieces"));
        assert!(win.ends_with(
            " proxenos.mounts=after-ready \
             proxenos.mount9p.0=564:proxenos_mount_0:/workspace:rw \
             proxenos.mount9p.1=564:proxenos_mount_1:/harness:rw"
        ));

        // The word is for a Windows guest with shares, and for no other.
        let bare = guest_kernel_cmdline(
            GuestCmdlineShape::WindowsVm,
            &spec_with_mounts(vec![]),
            EGRESS_AND_INFERENCE,
        )
        .unwrap();
        assert!(!bare.contains("proxenos.mounts") && !fc.contains("proxenos.mounts"));

        let avf =
            guest_kernel_cmdline(GuestCmdlineShape::MacOsVm, &spec, EGRESS_AND_INFERENCE).unwrap();
        assert!(!avf.contains("proxenos.mounts"));
        assert!(!avf.contains("LANDLOCK") && !avf.contains("seccomp"));
        assert!(!avf.contains("data_pieces"));
    }

    /// Firecracker's two reserves are exactly the strings it was measured
    /// appending: without a harness image, and for the image's drive. The
    /// ceilings they give are pinned by the next test.
    #[test]
    fn the_firecracker_ceiling_reserves_what_it_appends() {
        let appended = " pci=off root=/dev/vda ro virtio_mmio.device=4K@0xc0001000:5 \
                        virtio_mmio.device=4K@0xc0002000:6";
        assert_eq!(appended.len(), FIRECRACKER_APPENDED_CMDLINE_BYTES);
        let drive = " virtio_mmio.device=4K@0xc0003000:7";
        assert_eq!(drive.len(), FIRECRACKER_APPENDED_DRIVE_BYTES);
    }

    /// The longest line each shape takes, without and with a harness image, through
    /// the calls that a create makes: one byte more is refused. Firecracker appends a
    /// token for the image's drive; the other two append nothing.
    #[test]
    fn a_harness_images_drive_lowers_the_firecracker_ceiling() {
        let image = Mount::HarnessImage {
            image: "/c/rid/harness_image".into(),
            guest: "/harness".into(),
        };
        for (shape, mounts, longest) in [
            (GuestCmdlineShape::Firecracker, vec![], 1952),
            (GuestCmdlineShape::Firecracker, vec![image.clone()], 1917),
            (GuestCmdlineShape::MacOsVm, vec![], 2047),
            (GuestCmdlineShape::MacOsVm, vec![image.clone()], 2047),
            (GuestCmdlineShape::WindowsVm, vec![], 2047),
            (GuestCmdlineShape::WindowsVm, vec![image], 2047),
        ] {
            let line = |padding: usize| {
                let mut spec = spec_with_mounts(mounts.clone());
                spec.env.push(EnvEntry {
                    name: "PAD".into(),
                    value: EnvValue::Literal("a".repeat(padding)),
                });
                guest_kernel_cmdline(shape, &spec, GuestChannels::default())
            };
            let padding = longest - line(0).unwrap().len();
            assert_eq!(
                line(padding).unwrap().len(),
                longest,
                "{shape:?} {mounts:?}"
            );
            assert!(
                matches!(line(padding + 1), Err(SandboxError::InvalidSpec(_))),
                "{shape:?} {mounts:?} takes more than {longest} bytes"
            );
        }
    }

    /// A spec carrying only `mounts` — no env, no networking — so the line
    /// below holds nothing but the mount plan and the platform plumbing.
    fn spec_with_mounts(mounts: Vec<Mount>) -> SandboxSpec {
        SandboxSpec {
            mounts,
            env: Vec::new(),
            networking: NetworkingMode::None,
            ..brokered_claude_code_spec()
        }
    }

    /// HIGH-1 of the #459 `/tmp`-lens review (2026-10-01): a `:` in a guest
    /// mount path split the Firecracker guest's Landlock RW list.
    ///
    /// The list rides `PROXENOS_LANDLOCK_RW_PATHS` joined on `:`, and the
    /// entrypoint splits it on `:` (`apply_landlock_from_env`). A tmpfs at
    /// `/x:/` therefore granted the guest landlock RW on `/` — and a tmpfs is
    /// admitted to a `SandboxLifecycle` holder attenuated to
    /// `allow_writable_binds: false`. The first half reads the hazard off the
    /// env string alone (the instrument: the token builder has no defence of
    /// its own); the second is the door, which must refuse the spec typed.
    #[test]
    fn a_colon_guest_path_is_refused_before_it_splits_the_landlock_rw_list() {
        // `/x:/` is the review's repro; `/x:/usr` is in normal form, so the
        // `:` rule alone stands between it and landlock RW on `/usr`.
        for (guest, injected) in [("/x:/", "/"), ("/x:/usr", "/usr")] {
            let spec = spec_with_mounts(vec![Mount::Tmpfs {
                guest: guest.into(),
                size_bytes: 1 << 20,
            }]);
            let [_, rw] = landlock_env_tokens(&spec);
            let entries: Vec<&str> = rw
                .strip_prefix("PROXENOS_LANDLOCK_RW_PATHS=")
                .expect("the RW token")
                .split(':')
                .filter(|entry| !entry.is_empty())
                .collect();
            assert!(
                entries.contains(&injected),
                "instrument: the entrypoint's split must yield {injected:?} as its own RW \
                 entry, got {entries:?}"
            );

            match guest_kernel_cmdline(
                GuestCmdlineShape::Firecracker,
                &spec,
                GuestChannels::default(),
            ) {
                Err(SandboxError::InvalidSpec(message))
                    if message.contains(&format!("{guest:?}")) && message.contains("':'") => {}
                other => panic!(
                    "a {guest:?} tmpfs must be refused typed, naming the path and the rule; got \
                     {other:?} (the guest would arm landlock RW on {entries:?})"
                ),
            }
        }
    }

    /// HIGH-2 of the same review: whitespace in a guest mount path forged
    /// kernel-command-line tokens on all three VM shapes.
    ///
    /// The mount tokens embed the guest path raw, and the guest splits the
    /// line with `split_whitespace` (the UNICODE set — R24's class, which
    /// `validate_cmdline_env_literal` closed for env literals only). Each row
    /// reads the forged token off the line the shape's own builders assemble
    /// (the instrument), then asks the door, which must refuse it typed.
    #[test]
    fn a_whitespace_guest_path_is_refused_before_it_forges_a_cmdline_token() {
        const FORGED: &str = "proxenos.seccomp=off";
        for separator in [' ', '\t', '\u{a0}', '\u{85}', '\u{2028}'] {
            let guest = format!("/a{separator}{FORGED}{separator}/b");
            let mounts = [
                Mount::Tmpfs {
                    guest: guest.clone().into(),
                    size_bytes: 1 << 20,
                },
                Mount::Bind {
                    host: "/tmp/h".into(),
                    guest: guest.clone().into(),
                    readonly: false,
                },
            ];
            for mount in mounts {
                let spec = spec_with_mounts(vec![mount]);
                for shape in [
                    GuestCmdlineShape::Firecracker,
                    GuestCmdlineShape::MacOsVm,
                    GuestCmdlineShape::WindowsVm,
                ] {
                    let tokens = match shape {
                        GuestCmdlineShape::Firecracker => {
                            firecracker_mount_tokens(
                                &spec.mounts,
                                spec.limits.memory_bytes,
                                true,
                                None,
                            )
                            .unwrap()
                            .0
                        }
                        GuestCmdlineShape::MacOsVm => {
                            macos_vm_mount_tokens(&spec.mounts, None).unwrap().0
                        }
                        GuestCmdlineShape::WindowsVm => {
                            crate::codec::translate_windows_mounts(
                                &spec.mounts,
                                HCS_PLAN9_PORT,
                                None,
                            )
                            .unwrap()
                            .0
                        }
                    };
                    let line = assemble_guest_cmdline(
                        shape,
                        SandboxId(uuid::Uuid::max()),
                        &"ff".repeat(32),
                        None,
                        &[],
                        &tokens,
                        false,
                    )
                    .unwrap();
                    assert!(
                        line.split_whitespace().any(|token| token == FORGED),
                        "instrument: {shape:?} {guest:?} must forge {FORGED:?} in {line:?}"
                    );

                    match guest_kernel_cmdline(shape, &spec, GuestChannels::default()) {
                        Err(SandboxError::InvalidSpec(message))
                            if message.contains("whitespace") => {}
                        other => panic!(
                            "{shape:?}: a guest path holding {separator:?} must be refused typed; \
                             got {other:?}"
                        ),
                    }
                }
            }
        }
    }

    /// The residual the adversarial pass found past `char::is_whitespace`:
    /// the guest KERNEL tokenizes its command line by byte (`next_arg` tests
    /// `isspace` on each byte), and its ctype table counts 0xA0, Latin-1's
    /// no-break space, as a space (`_S|_SP` at 160 in `lib/ctype.c`, read on
    /// odin's 7.2.5 tree). 0xA0 is also a UTF-8 continuation byte: `à` is
    /// `C3 A0`. So a path the guest's own `split_whitespace` reads as one
    /// token is two to the kernel, and the second is a kernel parameter the
    /// path's author chose: `lsm=capability…` leaves Landlock out of the
    /// guest's LSM list. The instrument splits each line as the kernel does;
    /// the door must refuse the path typed.
    #[test]
    fn a_non_ascii_guest_path_is_refused_before_the_kernel_splits_it() {
        let kernel_args = |line: &str| -> Vec<Vec<u8>> {
            line.as_bytes()
                .split(|byte| matches!(byte, 0x09..=0x0d | 0x20 | 0xa0))
                .filter(|arg| !arg.is_empty())
                .map(<[u8]>::to_vec)
                .collect()
        };
        let guest = "/a\u{e0}lsm=capability";
        assert!(!guest.chars().any(char::is_whitespace));
        let spec = spec_with_mounts(vec![Mount::Tmpfs {
            guest: guest.into(),
            size_bytes: 1 << 20,
        }]);
        for shape in [
            GuestCmdlineShape::Firecracker,
            GuestCmdlineShape::MacOsVm,
            GuestCmdlineShape::WindowsVm,
        ] {
            let tokens = match shape {
                GuestCmdlineShape::Firecracker => {
                    firecracker_mount_tokens(&spec.mounts, spec.limits.memory_bytes, true, None)
                        .unwrap()
                        .0
                }
                GuestCmdlineShape::MacOsVm => macos_vm_mount_tokens(&spec.mounts, None).unwrap().0,
                GuestCmdlineShape::WindowsVm => {
                    crate::codec::translate_windows_mounts(&spec.mounts, HCS_PLAN9_PORT, None)
                        .unwrap()
                        .0
                }
            };
            let line = assemble_guest_cmdline(
                shape,
                SandboxId(uuid::Uuid::max()),
                &"ff".repeat(32),
                None,
                &[],
                &tokens,
                false,
            )
            .unwrap();
            assert!(
                !line
                    .split_whitespace()
                    .any(|token| token.starts_with("lsm=")),
                "instrument: the guest's own parse sees one token in {line:?}"
            );
            assert!(
                kernel_args(&line)
                    .iter()
                    .any(|arg| arg.starts_with(b"lsm=capability")),
                "instrument: {shape:?}'s kernel must see a forged lsm= parameter in {line:?}"
            );

            match guest_kernel_cmdline(shape, &spec, GuestChannels::default()) {
                Err(SandboxError::InvalidSpec(message)) if message.contains("not ASCII") => {}
                other => panic!(
                    "{shape:?}: a guest path the kernel splits must be refused typed; got {other:?}"
                ),
            }
        }
    }

    /// The guest kernel's own tokenizer, `next_arg` in `lib/cmdline.c`: it
    /// skips `isspace` bytes, then reads an argument up to the next `isspace`
    /// byte outside double quotes, and a `"` anywhere toggles the quote. Its
    /// `isspace` is the Latin-1 ctype table's: 0x09–0x0D, 0x20 and 0xA0 (`_S`
    /// at 160, read on odin's 7.2.5 tree).
    fn kernel_next_args(line: &str) -> Vec<String> {
        let space = |byte: u8| matches!(byte, 0x09..=0x0d | 0x20 | 0xa0);
        let bytes = line.as_bytes();
        let mut args = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            while i < bytes.len() && space(bytes[i]) {
                i += 1;
            }
            if i == bytes.len() {
                break;
            }
            let start = i;
            let mut in_quote = false;
            while i < bytes.len() && (in_quote || !space(bytes[i])) {
                if bytes[i] == b'"' {
                    in_quote = !in_quote;
                }
                i += 1;
            }
            args.push(String::from_utf8_lossy(&bytes[start..i]).into_owned());
        }
        args
    }

    /// R24, revisited (#459's Linux review, lens 2, and this PR's
    /// adversarial pass). R24 refused a literal holding Unicode whitespace or
    /// a control character, which is what the ENTRYPOINT splits on. The guest
    /// KERNEL tokenizes the same line by byte: 0xA0 inside a character's UTF-8
    /// (`à` is C3 A0) is a space to it, so `X=aàlsm=capability` hands the
    /// kernel a clean `lsm=capability` argument (Landlock left out of the
    /// guest's LSM list); and `"` opens a quote that swallows every token
    /// after it (the run dir's tmpfs, Firecracker's appended devices), so the
    /// VM does not boot. The instrument reads both off the assembled line; the
    /// door, `guest_env_literals` on every VM shape, must refuse them typed.
    #[test]
    fn a_literal_the_guest_kernel_would_split_or_quote_is_refused() {
        let tokens = vec![super::super::guest_run_dir_tmpfs_token(0)];
        // Every row is judged before the test fails, so a red run shows each
        // instrument holding and each admitted row.
        let mut admitted: Vec<String> = Vec::new();
        let rows: [(&str, &str); 4] = [
            ("a\u{e0}lsm=capability", "0xA0"),
            ("x\u{120}lsm=capability", "0xA0"),
            ("a\"b", "quoting"),
            ("\"", "quoting"),
        ];
        for (value, rule) in rows {
            let literal = format!("X={value}");
            for shape in [
                GuestCmdlineShape::Firecracker,
                GuestCmdlineShape::MacOsVm,
                GuestCmdlineShape::WindowsVm,
            ] {
                let line = assemble_guest_cmdline(
                    shape,
                    SandboxId(uuid::Uuid::max()),
                    &"ff".repeat(32),
                    None,
                    std::slice::from_ref(&literal),
                    &tokens,
                    false,
                )
                .unwrap();
                let ours: Vec<&str> = line.split_whitespace().collect();
                let kernels = kernel_next_args(&line);
                assert!(
                    ours.contains(&format!("proxenos.env.0={literal}").as_str()),
                    "instrument: the entrypoint reads the literal as one token in {line:?}"
                );
                if rule == "0xA0" {
                    assert!(
                        kernels.iter().any(|arg| arg == "lsm=capability"),
                        "instrument: {shape:?}'s kernel must see a forged `lsm=capability` in \
                         {kernels:?}"
                    );
                } else {
                    assert!(
                        ours.iter().any(|t| t.starts_with("proxenos.tmpfs.0="))
                            && !kernels
                                .iter()
                                .any(|arg| arg.starts_with("proxenos.tmpfs.0=")),
                        "instrument: {shape:?}'s kernel must lose the run-dir token inside the \
                         quote: {kernels:?}"
                    );
                }

                let spec = SandboxSpec {
                    env: vec![EnvEntry {
                        name: "X".into(),
                        value: EnvValue::Literal(value.into()),
                    }],
                    ..spec_with_mounts(Vec::new())
                };
                match guest_kernel_cmdline(shape, &spec, GuestChannels::default()) {
                    Err(SandboxError::InvalidSpec(message)) if message.contains(rule) => {
                        assert!(!message.contains("lsm=capability"), "never echo the value");
                    }
                    other => {
                        admitted.push(format!("{shape:?} {value:?} (wants {rule}): {other:?}"))
                    }
                }
            }
        }
        assert!(
            admitted.is_empty(),
            "every row must be refused typed, naming its rule; admitted:\n{}",
            admitted.join("\n")
        );
    }

    /// R24 admits non-ASCII text a kernel reads whole (`José`), and every VM
    /// shape carries it. Firecracker used to refuse it, citing an ASCII-only
    /// loader; release-readiness T7c measured v1.16.2, shipped then, carrying
    /// `José` and `日本` whole to the guest kernel (`future/0187`), and the
    /// live arm `live_fc_carries_a_non_ascii_env_literal` reads it back in an exec.
    #[test]
    fn every_vm_shape_carries_a_non_ascii_literal() {
        for value in ["Jos\u{e9}", "\u{65e5}\u{672c}"] {
            let spec = SandboxSpec {
                env: vec![EnvEntry {
                    name: "GIT_AUTHOR_NAME".into(),
                    value: EnvValue::Literal(value.into()),
                }],
                ..spec_with_mounts(Vec::new())
            };
            for shape in [
                GuestCmdlineShape::Firecracker,
                GuestCmdlineShape::MacOsVm,
                GuestCmdlineShape::WindowsVm,
            ] {
                let line = guest_kernel_cmdline(shape, &spec, GuestChannels::default())
                    .unwrap_or_else(|e| panic!("{shape:?} carries {value:?}: {e:?}"));
                assert!(line.contains(&format!("GIT_AUTHOR_NAME={value}")), "{line}");
            }
        }
    }

    /// A request cannot replace the guest's Landlock paths with its own: proxd's
    /// two entries come after the spec's, and the guest sets the entries in
    /// order, so the last one stands (`apply_env_from_cmdline` in the
    /// entrypoint).
    #[test]
    fn a_specs_own_landlock_paths_do_not_stand() {
        let mut spec = spec_with_mounts(Vec::new());
        for name in ["PROXENOS_LANDLOCK_RO_PATHS", "PROXENOS_LANDLOCK_RW_PATHS"] {
            spec.env.push(EnvEntry {
                name: name.into(),
                value: EnvValue::Literal("/:/usr".into()),
            });
        }
        let (env, _) = guest_env_literals(
            GuestCmdlineShape::Firecracker,
            &spec,
            GuestChannels::default(),
        )
        .unwrap();
        for ours in landlock_env_tokens(&spec) {
            let (name, _) = ours.split_once('=').unwrap();
            let entries: Vec<_> = env
                .iter()
                .filter(|e| e.split_once('=').is_some_and(|(n, _)| n == name))
                .collect();
            assert_eq!(entries.len(), 2, "instrument: the spec's entry is carried");
            assert_eq!(entries.last(), Some(&&ours), "the last one is proxd's");
        }
    }

    /// A credential is never on a VM's command line, neither its name nor its
    /// handle: it waits for the handshake. No broker is asked here, so its value
    /// does not exist yet.
    #[test]
    fn a_credential_waits_for_the_handshake_and_is_on_no_command_line() {
        let handle_id = proxenos_types::HandleId(uuid::Uuid::new_v4());
        let mut spec = spec_with_mounts(Vec::new());
        spec.env = vec![
            EnvEntry {
                name: "PLAIN".into(),
                value: EnvValue::Literal("visible".into()),
            },
            EnvEntry {
                name: "API_TOKEN".into(),
                value: EnvValue::Credential {
                    handle_id,
                    operation: proxenos_capabilities::CredentialOperation::EnvInject(
                        "API_TOKEN".into(),
                    ),
                },
            },
        ];
        for shape in [
            GuestCmdlineShape::Firecracker,
            GuestCmdlineShape::MacOsVm,
            GuestCmdlineShape::WindowsVm,
        ] {
            let (_, pending) = guest_env_literals(shape, &spec, GuestChannels::default()).unwrap();
            assert_eq!(pending.len(), 1, "{shape:?}");
            assert_eq!(pending[0].name, "API_TOKEN");
            assert_eq!(pending[0].handle_id, handle_id);
            let line = guest_kernel_cmdline(shape, &spec, GuestChannels::default()).unwrap();
            assert!(line.contains("PLAIN=visible"), "instrument: {line}");
            assert!(!line.contains("API_TOKEN"), "{line}");
            assert!(!line.contains(&handle_id.to_string()), "{line}");
        }
    }

    /// The agent channel's env appears exactly once even when the spec
    /// carries a colliding entry (retain-then-push).
    #[test]
    fn the_agent_env_is_retained_then_pushed() {
        let mut spec = brokered_claude_code_spec();
        spec.env.push(EnvEntry {
            name: "SSH_AUTH_SOCK".into(),
            value: EnvValue::Literal("/elsewhere".into()),
        });
        let (env, _) = guest_env_literals(
            GuestCmdlineShape::MacOsVm,
            &spec,
            GuestChannels {
                agent: true,
                ..EGRESS_AND_INFERENCE
            },
        )
        .unwrap();
        let socks: Vec<_> = env
            .iter()
            .filter(|e| e.starts_with("SSH_AUTH_SOCK="))
            .collect();
        assert_eq!(
            socks,
            vec![&format!(
                "SSH_AUTH_SOCK={}",
                crate::agent::AGENT_GUEST_SOCKET
            )]
        );
    }

    /// The bundled Firecracker release on which non-ASCII literals were
    /// measured to ride whole (2026-12-23; `future/0187`, which measured
    /// v1.16.1 and v1.16.2).
    const NON_ASCII_MEASURED_VMM: &str = "v1.19.0";

    /// `future/0187`: Firecracker carries non-ASCII literals because the
    /// bundled VMM was measured to. A re-pin of the bundled VMM fails here
    /// until someone re-runs the live arm against it and bumps the const.
    ///
    /// This pins the BUNDLE, not every VMM the daemon accepts: an operator
    /// override the probe admits (v1.19.0 or a later v1.19.x) is presumed to
    /// carry it on the same basis as every other feature of that line, and
    /// only v1.19.0 of it was measured. If a VMM ever rejected the
    /// token, a configure call (boot-source or InstanceStart) would return
    /// non-2xx and create would fail loudly
    /// (the VMM killed, `sandbox.create_failed` audited, `internal` on the
    /// wire; `FirecrackerBackend`'s configure step), never pass silently.
    #[test]
    fn non_ascii_carry_is_measured_on_the_pinned_vmm() {
        let script = include_str!("../../../../assets/firecracker-vmm/fetch.sh");
        let pinned = script
            .lines()
            .find_map(|l| l.strip_prefix("FC_VERSION=\""))
            .and_then(|v| v.strip_suffix('"'))
            .expect("fetch.sh pins FC_VERSION=\"vX.Y.Z\"");
        assert_eq!(
            pinned, NON_ASCII_MEASURED_VMM,
            "the bundled Firecracker moved off the release that was measured carrying \
             non-ASCII env literals: run live_fc_carries_a_non_ascii_env_literal \
             (PROXENOS_LIVE_FIRECRACKER_TESTS=1) against {pinned}, then set \
             NON_ASCII_MEASURED_VMM to it (or restore a Firecracker refusal if it fails)"
        );
    }

    /// A Bind's token names its mode, and the share that goes with it carries the
    /// same: each its own, in mount order, whatever stands beside it.
    #[test]
    fn a_firecracker_share_carries_its_binds_mode() {
        let bind = |name: &str, readonly| Mount::Bind {
            host: PathBuf::from(format!("/srv/{name}")),
            guest: PathBuf::from(format!("/{name}")),
            readonly,
        };
        let mounts = [
            bind("a", true),
            bind("b", false),
            Mount::Tmpfs {
                guest: PathBuf::from("/scratch"),
                size_bytes: 1 << 20,
            },
            bind("c", true),
        ];
        let (tokens, shares) = firecracker_mount_tokens(&mounts, 1 << 30, true, None).unwrap();
        let tokens: Vec<&str> = tokens
            .iter()
            .filter(|token| token.starts_with("proxenos.mount9p."))
            .map(String::as_str)
            .collect();
        assert_eq!(
            tokens,
            [
                "proxenos.mount9p.0=52003:proxenos_share_0:/a:ro",
                "proxenos.mount9p.1=52004:proxenos_share_1:/b:rw",
                "proxenos.mount9p.2=52005:proxenos_share_2:/c:ro",
            ]
        );
        assert_eq!(
            shares,
            [
                (0, PathBuf::from("/srv/a"), true),
                (1, PathBuf::from("/srv/b"), false),
                (2, PathBuf::from("/srv/c"), true),
            ]
        );
    }

    /// A share of either mode needs landlock on this side, and counts towards the
    /// most that a sandbox can have.
    #[test]
    fn a_firecracker_share_is_refused_alike_in_either_mode() {
        for readonly in [true, false] {
            let binds = |n: u32| -> Vec<Mount> {
                (0..n)
                    .map(|i| Mount::Bind {
                        host: PathBuf::from(format!("/srv/{i}")),
                        guest: PathBuf::from(format!("/g{i}")),
                        readonly,
                    })
                    .collect()
            };
            let tokens = |n, landlock| firecracker_mount_tokens(&binds(n), 1 << 30, landlock, None);
            assert!(tokens(MAX_P9_SHARES, true).is_ok(), "readonly {readonly}");
            for (refused, why) in [
                (tokens(MAX_P9_SHARES + 1, true), "too many Bind shares"),
                (
                    tokens(1, false),
                    "host Bind shares require a working Landlock",
                ),
            ] {
                assert!(
                    matches!(&refused, Err(SandboxError::FeatureUnsupported(m)) if m.contains(why)),
                    "readonly {readonly}: {refused:?}"
                );
            }
        }
    }

    /// The Firecracker guest's `/tmp` tmpfs: added after the run dir unless
    /// a spec mount is at or under `/tmp` (a tmpfs or a Bind, any of
    /// which the platform tmpfs would hide), sized at half the guest's RAM
    /// with a floor so it is never `size=0` (unlimited).
    #[test]
    fn firecracker_tmp_tmpfs_table() {
        let run_dir = |i: usize| super::super::guest_run_dir_tmpfs_token(i);
        let mib = 1u64 << 20;
        let rows: Vec<(&str, Vec<Mount>, u64, Vec<String>)> = vec![
            (
                "no mounts: the run dir, then /tmp at half of 256 MiB",
                vec![],
                256 * mib,
                vec![run_dir(0), format!("proxenos.tmpfs.1=/tmp:{}", 128 * mib)],
            ),
            (
                "a spec tmpfs elsewhere shifts both indices",
                vec![Mount::Tmpfs {
                    guest: PathBuf::from("/scratch"),
                    size_bytes: mib,
                }],
                64 * mib,
                vec![
                    format!("proxenos.tmpfs.0=/scratch:{mib}"),
                    run_dir(1),
                    format!("proxenos.tmpfs.2=/tmp:{}", 32 * mib),
                ],
            ),
            (
                "a spec tmpfs at /tmp: no second one",
                vec![Mount::Tmpfs {
                    guest: PathBuf::from("/tmp"),
                    size_bytes: mib,
                }],
                64 * mib,
                vec![format!("proxenos.tmpfs.0=/tmp:{mib}"), run_dir(1)],
            ),
            (
                "a writable Bind at /tmp/ (trailing slash): no tmpfs over it",
                vec![Mount::Bind {
                    host: PathBuf::from("/srv/t"),
                    guest: PathBuf::from("/tmp/"),
                    readonly: false,
                }],
                64 * mib,
                vec![
                    "proxenos.mount9p.0=52003:proxenos_share_0:/tmp/:rw".to_string(),
                    run_dir(0),
                ],
            ),
            (
                "a tiny guest still gets a bounded /tmp, never size=0",
                vec![],
                1,
                vec![run_dir(0), format!("proxenos.tmpfs.1=/tmp:{mib}")],
            ),
            (
                "a spec mount under /tmp: no /tmp tmpfs over it",
                vec![Mount::Tmpfs {
                    guest: PathBuf::from("/tmp/work"),
                    size_bytes: mib,
                }],
                64 * mib,
                vec![format!("proxenos.tmpfs.0=/tmp/work:{mib}"), run_dir(1)],
            ),
            (
                "a sibling sharing the prefix is not under /tmp",
                vec![Mount::Tmpfs {
                    guest: PathBuf::from("/tmpdata"),
                    size_bytes: mib,
                }],
                64 * mib,
                vec![
                    format!("proxenos.tmpfs.0=/tmpdata:{mib}"),
                    run_dir(1),
                    format!("proxenos.tmpfs.2=/tmp:{}", 32 * mib),
                ],
            ),
        ];
        for (label, mounts, memory, want) in rows {
            let (tokens, _) = firecracker_mount_tokens(&mounts, memory, true, None).unwrap();
            assert_eq!(tokens, want, "{label}");
        }
    }
}
