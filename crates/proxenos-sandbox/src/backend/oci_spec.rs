// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Build the OCI runtime spec ([`Spec`]) that libcontainer reads
//! from the sandbox's bundle directory.
//!
//! [`build_spec`] is a pure function: it takes the
//! [`SandboxSpec`], the resolved environment
//! variables (4.4c will pass credential-resolved entries here; 4.4a
//! only handles literal entries), and a few platform-derived
//! parameters, and produces a [`Spec`] ready to JSON-serialize into
//! `${bundle}/config.json`.
//!
//! Milestone 4.4a covers the create-time skeleton: rootfs, process,
//! namespaces, basic mounts, resource limits, masked paths,
//! `noNewPrivileges`, user-namespace mapping. Seccomp and landlock
//! arrive in 4.4b; daemon-socket bind-mount and credential env
//! injection arrive in 4.4c.
//!
//! Reference: PRD lines 305–321 (`docs/foundation/phase-4-sandboxing-substrate.md`).

use crate::backend::landlock as landlock_paths;
use crate::backend::seccomp;
use crate::error::SandboxError;
use crate::spec::{Mount as SbMount, NetworkingMode, ResourceLimits, SandboxSpec};
use oci_spec::runtime::{
    Capability, Linux, LinuxBuilder, LinuxCapabilities, LinuxCapabilitiesBuilder, LinuxIdMapping,
    LinuxIdMappingBuilder, LinuxNamespace, LinuxNamespaceBuilder, LinuxNamespaceType,
    LinuxResources, LinuxResourcesBuilder, Mount as OciMount, MountBuilder, Process,
    ProcessBuilder, Root, RootBuilder, Spec, SpecBuilder,
};
use proxenos_types::SandboxId;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

// The in-sandbox egress relay address is the shared
// `crate::egress::EGRESS_RELAY_ADDR` (defined in the always-compiled
// egress module so the macOS backend can reference the same value —
// this module is `cfg(target_os = "linux")`).
use crate::egress::EGRESS_RELAY_ADDR;

/// Per-sandbox parameters [`build_spec`] doesn't read from the
/// public [`SandboxSpec`].
#[derive(Debug, Clone)]
pub struct BuildContext<'a> {
    /// Identifier the new sandbox will carry through its lifetime;
    /// also used as the libcontainer container ID and as the
    /// hostname seed inside the UTS namespace.
    pub sandbox_id: SandboxId,
    /// Daemon's UID on the host. Mapped to UID 0 inside the user
    /// namespace so the container's init runs as "root inside,
    /// daemon outside."
    pub host_uid: u32,
    /// Daemon's GID on the host. Same mapping shape as `host_uid`.
    pub host_gid: u32,
    /// `${state_dir}/base-image` — the unpacked rootfs from
    /// milestone 4.3. The Spec's `root.path` points here.
    pub rootfs_path: &'a Path,
    /// `${state_dir}/sandboxes/<id>` — bundle path; the spec is
    /// serialized to `<bundle>/config.json`.
    pub bundle_path: &'a Path,
    /// Path to the daemon's listening Unix socket on the host.
    /// Bind-mounted into the sandbox at `/run/proxenos/daemon.sock`
    /// so the entrypoint's control-channel handshake (4.4c-1) can
    /// reach the daemon.
    pub daemon_socket_path: &'a Path,
    /// 32 hex bytes (64 chars) injected as `PROXENOS_SANDBOX_NONCE`
    /// in `process.env`. The entrypoint reads this on
    /// `--daemon` startup; 4.4c-1 verifies it during the handshake.
    pub nonce_hex: &'a str,
    /// Whether the daemon's egress proxy is wired, for `DnsAllowList`
    /// networking (v1.0/3.4). When `Some`, [`build_spec`] injects the
    /// `PROXENOS_EGRESS_PROXY` / `http(s)_proxy` env that points the
    /// harness at the in-sandbox relay. The egress socket itself does
    /// NOT ride in via this spec: youki 0.6.0 cannot bind-mount a
    /// socket file, so `native_linux` hard-links the shared
    /// `egress.sock` into the per-sandbox control directory, which the
    /// `DaemonSocket` arm already directory-bind-mounts onto
    /// `/run/proxenos` (see `docs/future/0010`). `None` (tests,
    /// non-egress builds) ⇒ a `DnsAllowList` sandbox gets no egress
    /// path (fail-closed). The path is retained for forensics /
    /// symmetry with the hard-link source.
    pub egress_socket_path: Option<&'a Path>,
    /// Whether the daemon's inference-channel sink is wired
    /// (v1.0/phase-7). When `true` AND the spec carries
    /// `Mount::InferenceSocket`, [`build_spec`] injects
    /// `PROXENOS_INFERENCE_LISTEN` — the env that both gates the
    /// entrypoint's in-guest pump and tells it where to bind (the
    /// `PROXENOS_EGRESS_PROXY` precedent). The socket itself rides the
    /// control-dir bind (`native_linux` binds `inference.sock` beside
    /// `daemon.sock`); `false` (tests, non-endpoint builds) ⇒ no pump,
    /// fail-closed.
    pub inference_wired: bool,
}

/// Build the OCI runtime [`Spec`] for a native-Linux sandbox.
///
/// `env_resolved` is the literal-string env entries from the
/// `SandboxSpec` after credential resolution (4.4c expands
/// `EnvValue::Credential` here; 4.4a only emits the literals).
/// Each entry is `KEY=VALUE`.
pub fn build_spec(
    spec: &SandboxSpec,
    ctx: BuildContext<'_>,
    env_resolved: &[String],
) -> Result<Spec, SandboxError> {
    if matches!(spec.networking, NetworkingMode::Host) {
        // Per PRD line 750: Host networking is FeatureUnsupported in v1.
        return Err(SandboxError::FeatureUnsupported(
            "NetworkingMode::Host requires a build-time feature flag not enabled in this build"
                .into(),
        ));
    }

    // Compute landlock allow-list paths from the spec mounts and
    // inject them as colon-joined env vars. The entrypoint binary
    // reads these and applies the ruleset before mode dispatch
    // (4.4b Decision 5).
    let (ro_paths, rw_paths) = landlock_paths::compute_paths(spec);
    let mut env_with_landlock: Vec<String> = env_resolved.to_vec();
    env_with_landlock.push(format!(
        "PROXENOS_LANDLOCK_RO_PATHS={}",
        join_paths_colon(&ro_paths)
    ));
    env_with_landlock.push(format!(
        "PROXENOS_LANDLOCK_RW_PATHS={}",
        join_paths_colon(&rw_paths)
    ));
    // A rootless sandbox's rootfs is mount-RO (`rootfs_ro_mount`), which
    // would satisfy the entrypoint's "a non-enforcing ruleset is fine on a
    // read-only `/`" backstop; but its writable mounts (`/dev`) still rest on
    // Landlock, so it keeps refusing (operator, 2026-10-18). Root and the VM
    // tiers never set it.
    if ctx.host_uid != 0 {
        env_with_landlock.push(format!("{LANDLOCK_REQUIRED_ENV}=1"));
    }

    // Egress proxy env (v1.0/3.4): for `DnsAllowList`, point
    // the harness's HTTP clients at the in-sandbox relay the entrypoint
    // starts on `PROXENOS_EGRESS_PROXY`, which forwards to the egress
    // socket that rides in via the `/run/proxenos` control-dir bind
    // (hard-linked per-sandbox in `native_linux`; see docs/future/0010).
    // Gated on the egress proxy being wired so a DnsAllowList sandbox
    // built without one gets no egress path (fail-closed).
    if matches!(spec.networking, NetworkingMode::DnsAllowList(_))
        && ctx.egress_socket_path.is_some()
    {
        env_with_landlock.push(format!("PROXENOS_EGRESS_PROXY={EGRESS_RELAY_ADDR}"));
        let proxy_url = format!("http://{EGRESS_RELAY_ADDR}");
        for key in ["http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY"] {
            env_with_landlock.push(format!("{key}={proxy_url}"));
        }
        // Guest-loopback targets must NEVER route through the egress relay:
        // proxying 127.0.0.1 is meaningless at best, and for the
        // v1.0/phase-7 inference pump it is fatal — the harness's HTTP
        // client would send the brokered request as an absolute-form
        // plain-HTTP request the CONNECT-only proxy answers with a bodyless
        // 400 (live-found at the 7.4 AVF flagship: claude honors
        // `http_proxy` even for 127.0.0.1; the decision-1 "NO_PROXY bypass"
        // must be injected, not assumed). Both spellings: clients differ on
        // case.
        for key in ["NO_PROXY", "no_proxy"] {
            env_with_landlock.push(format!("{key}=localhost,127.0.0.1,::1"));
        }
        // Clients that read none of the above — the VM tiers' twin in
        // `cmdline.rs` says which and why. A recipe that sets either name
        // keeps its own value.
        for (key, value) in [
            ("NODE_USE_ENV_PROXY", "1".to_string()),
            ("YARN_HTTPS_PROXY", proxy_url.clone()),
        ] {
            if !spec.env.iter().any(|e| e.name == key) {
                env_with_landlock.push(format!("{key}={value}"));
            }
        }
    }

    if spec.mounts.iter().any(|mount| {
        matches!(
            mount,
            SbMount::AgentSocket {
                capability_id: Some(_),
                ..
            }
        )
    }) {
        env_with_landlock.retain(|entry| !entry.starts_with("SSH_AUTH_SOCK="));
        env_with_landlock.push(format!(
            "SSH_AUTH_SOCK={}",
            crate::agent::AGENT_GUEST_SOCKET
        ));
    }

    // Inference-channel env (v1.0/phase-7): gate + bind address for the
    // entrypoint's in-guest pump, mirroring the egress relay env above.
    // Only when the directive is in the spec AND the daemon wired the
    // sink (fail-closed: no env ⇒ no pump ⇒ no listener in the guest).
    if ctx.inference_wired && spec.mounts.contains(&SbMount::InferenceSocket) {
        env_with_landlock.push(format!(
            "{}={}",
            crate::inference::INFERENCE_LISTEN_ENV,
            crate::inference::INFERENCE_GUEST_ADDR
        ));
    }

    let process = build_process(spec, &ctx, &env_with_landlock)?;
    // The rootfs is a read-only mount in both modes; landlock sits beneath
    // it. A root daemon uses OCI `root.readonly`. A rootless daemon cannot:
    // youki 0.6.0's root remount (`MS_RDONLY | MS_REMOUNT | MS_BIND`) does
    // not restate the source mount's `nosuid`/`nodev`, which the kernel
    // locks into a user namespace, so it EPERMs wherever the base image
    // sits on such a mount (a `/tmp` tmpfs). It gets [`rootfs_ro_mount`]
    // instead: youki binds by `open_tree` + `mount_setattr`, which only
    // ADDS the read-only flag. Landlock alone cannot stop chmod, chown,
    // utime or xattr writes to the base image every sandbox shares
    // (docs/future/0277).
    let rootless = ctx.host_uid != 0;
    let root = build_root(ctx.rootfs_path, !rootless)?;
    let mut mounts = build_mounts(spec, ctx.daemon_socket_path)?;
    if rootless {
        mounts.push(rootfs_ro_mount(ctx.rootfs_path)?);
    }
    let linux = build_linux(spec, &ctx)?;

    SpecBuilder::default()
        .version(oci_spec::runtime::Spec::default().version().clone())
        .hostname(format!("sandbox-{}", short_id(&ctx.sandbox_id)))
        .root(root)
        .process(process)
        .mounts(mounts)
        .linux(linux)
        .build()
        .map_err(|e| SandboxError::Backend(format!("oci-spec build: {e}")))
}

/// Process subtree: argv, env, working directory, capability set,
/// noNewPrivileges, user (UID 0 inside the container).
fn build_process(
    spec: &SandboxSpec,
    ctx: &BuildContext<'_>,
    env_resolved: &[String],
) -> Result<Process, SandboxError> {
    let argv = derive_argv(spec);
    let env = derive_env(env_resolved, ctx);

    ProcessBuilder::default()
        .terminal(false)
        .user(oci_spec::runtime::User::default())
        .args(argv)
        .env(env)
        .cwd(PathBuf::from("/"))
        .no_new_privileges(true)
        .capabilities(capabilities_for(
            spec,
            ctx.egress_socket_path.is_some(),
            ctx.inference_wired,
        ))
        .build()
        .map_err(|e| SandboxError::Backend(format!("process spec: {e}")))
}

/// Capability set for the container init. Empty for every sandbox EXCEPT
/// one that needs the netns `lo` brought up: youki 0.6.0 (unlike runc)
/// leaves it administratively DOWN, and the entrypoint needs
/// `CAP_NET_ADMIN` to raise it before its loopback relays can bind —
/// the egress relay (`127.0.0.2:3128`, for a wired `DnsAllowList`
/// sandbox) and, since v1.0/phase-7, the inference pump
/// (`127.0.0.1:52002`, for a wired `Mount::InferenceSocket` sandbox).
///
/// The wired gates are load-bearing: each is the SAME condition under
/// which `build_spec` injects the relay's env (`PROXENOS_EGRESS_PROXY` /
/// `PROXENOS_INFERENCE_LISTEN` — what the entrypoint keys the bring-up +
/// cap-drop on). So the cap is granted iff the entrypoint will drop it —
/// a sandbox built without the wiring (the fail-closed case) stays fully
/// capless, never granted a cap it would then retain for life.
///
/// The cap is granted only in bounding/permitted/effective (NOT
/// inheritable/ambient), so it is NOT inherited by exec'd harness children
/// (which, with `no_new_privileges` + no file caps, get nothing). It is
/// also TRANSIENT: the entrypoint uses it once at startup to bring `lo`
/// up, then drops all capabilities (`drop_all_capabilities` in
/// `proxenos-agent-entrypoint`) BEFORE any relay thread or exec, so the
/// init runs its whole serving life at zero caps — matching the unwired
/// lockdown. (`docs/future/0010`; the upstream-correct fix that removes
/// even this transient grant is tracked in `docs/future/0012`.)
fn capabilities_for(
    spec: &SandboxSpec,
    egress_wired: bool,
    inference_wired: bool,
) -> LinuxCapabilities {
    let egress = egress_wired && matches!(spec.networking, NetworkingMode::DnsAllowList(_));
    let inference = inference_wired && spec.mounts.contains(&SbMount::InferenceSocket);
    if egress || inference {
        net_admin_capabilities()
    } else {
        empty_capabilities()
    }
}

fn net_admin_capabilities() -> LinuxCapabilities {
    let caps: HashSet<Capability> = HashSet::from([Capability::NetAdmin]);
    let empty: HashSet<Capability> = HashSet::new();
    LinuxCapabilitiesBuilder::default()
        .bounding(caps.clone())
        .effective(caps.clone())
        .inheritable(empty.clone())
        .permitted(caps)
        .ambient(empty)
        .build()
        .expect("LinuxCapabilities builder cannot fail")
}

/// Argv defaults to `["/usr/local/bin/proxenos-agent-entrypoint",
/// "--daemon"]` for long-lived sandboxes. Phase 4.4a's tests use
/// one-shot sandboxes that override this via a future
/// `SandboxSpec.argv_initial` field; until that field is added (PRD
/// alludes to it but doesn't ship it in 4.1's types), one-shot tests
/// override argv by rebuilding the spec post-`build_spec`.
fn derive_argv(_spec: &SandboxSpec) -> Vec<String> {
    vec![
        "/usr/local/bin/proxenos-agent-entrypoint".to_string(),
        "--daemon".to_string(),
    ]
}

/// Env: literals from the spec, plus sandbox-identification vars
/// every container gets. Credential injection is 4.4c's concern.
fn derive_env(env_resolved: &[String], ctx: &BuildContext<'_>) -> Vec<String> {
    let mut out: Vec<String> = env_resolved.to_vec();
    out.push(format!("PROXENOS_SANDBOX_ID={}", ctx.sandbox_id));
    out.push(format!("PROXENOS_SANDBOX_NONCE={}", ctx.nonce_hex));
    // PATH is required for the entrypoint to find /bin/echo etc. in
    // exec'd children. Standard Debian PATH.
    if !out.iter().any(|e| e.starts_with("PATH=")) {
        out.push("PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into());
    }
    out
}

/// Empty capability set across all five classes. With user
/// namespaces, the container init's effective caps inside the
/// namespace are bounded by the user-namespace mapping anyway;
/// dropping the bounding/permitted set is defense-in-depth in case
/// of a user-namespace escape.
fn empty_capabilities() -> LinuxCapabilities {
    let empty: HashSet<Capability> = HashSet::new();
    LinuxCapabilitiesBuilder::default()
        .bounding(empty.clone())
        .effective(empty.clone())
        .inheritable(empty.clone())
        .permitted(empty.clone())
        .ambient(empty)
        .build()
        .expect("LinuxCapabilities builder with empty sets cannot fail")
}

/// Set (to `1`) for a rootless sandbox: the entrypoint then refuses a
/// non-enforcing Landlock ruleset even on a read-only rootfs.
const LANDLOCK_REQUIRED_ENV: &str = "PROXENOS_LANDLOCK_REQUIRED";

/// Root: the bundled base image. `readonly` is OCI `root.readonly`, set for
/// a root daemon only; a rootless daemon's rootfs is made read-only by
/// [`rootfs_ro_mount`] (see the call site).
fn build_root(rootfs: &Path, readonly: bool) -> Result<Root, SandboxError> {
    RootBuilder::default()
        .path(rootfs.to_path_buf())
        .readonly(readonly)
        .build()
        .map_err(|e| SandboxError::Backend(format!("root spec: {e}")))
}

/// A rootless sandbox's read-only rootfs: a recursive bind of the rootfs onto
/// `/`, `ro` on the top mount only. It must be the LAST mount: youki applies
/// mounts in order, so the recursive clone carries every earlier submount
/// (`/proc`, `/dev`, `/tmp`, the user binds) with its own flags, and youki's
/// mount-point creation for the earlier mounts has already run on the
/// writable self-bind. youki pivots into this clone, which leaves the
/// writable self-bind beneath it unreachable.
fn rootfs_ro_mount(rootfs: &Path) -> Result<OciMount, SandboxError> {
    MountBuilder::default()
        .destination(PathBuf::from("/"))
        .source(rootfs.to_path_buf())
        .typ("bind".to_string())
        .options(vec!["rbind".to_string(), "ro".to_string()])
        .build()
        .map_err(|e| SandboxError::Backend(format!("rootfs read-only mount: {e}")))
}

/// The devpts instance's `max=`: the most ptys one container can hold.
/// Every `newinstance` devpts on the host draws on ONE pool,
/// `kernel.pty.max` minus `kernel.pty.reserve` (the reserve is kept for the
/// host's own instance): 4096 − 1024 = 3072 on odin (the kernel defaults,
/// read 2026-10-01). Unbounded, one sandbox opening `/dev/ptmx` in a loop
/// could take all of it, and every other container's `openpty` on the host
/// would fail. 256 is a twelfth of that pool, so it takes twelve sandboxes
/// at the cap to exhaust it, and it sits far above interactive use: one
/// pty per attach and one per tmux pane (the live tmux test holds 2).
pub(crate) const DEVPTS_MAX_PTYS: u32 = 256;

/// Mounts: the standard Linux container set (/proc, /sys, /dev,
/// /tmp tmpfs) plus user-supplied mounts from `spec.mounts`. The
/// daemon-socket bind-mount (4.4c-1) is emitted by
/// [`translate_mount`] when it sees [`SbMount::DaemonSocket`].
fn build_mounts(
    spec: &SandboxSpec,
    daemon_socket_path: &Path,
) -> Result<Vec<OciMount>, SandboxError> {
    let mut mounts: Vec<OciMount> = vec![
        simple_mount("/proc", "proc", "proc", &["nosuid", "noexec", "nodev"])?,
        simple_mount(
            "/sys",
            "sysfs",
            "sysfs",
            &["nosuid", "noexec", "nodev", "ro"],
        )?,
        simple_mount(
            "/dev",
            "tmpfs",
            "tmpfs",
            &["nosuid", "strictatime", "mode=755", "size=65536k"],
        )?,
        // /dev/pts: a per-container devpts instance — the substrate the
        // agent's `openpty` (v1.0/8.1 PTY attach) allocates its master
        // (`/dev/ptmx`) + slave (`/dev/pts/<n>`) pair from. libcontainer
        // mounts only what the spec lists, yet unconditionally creates the
        // `/dev/ptmx -> pts/ptmx` symlink (its `setup_ptmx`); WITHOUT this
        // mount that symlink dangles and `open("/dev/ptmx")` is ENOENT. The
        // omission was latent until 8.1 (the first in-container PTY consumer)
        // and live-found at the youki PTY twin on the devbox — the AVF guest
        // had devpts from its own VM boot, the container did not.
        //
        // `gid=5` (the host `tty` group, in the standard runc/docker option
        // set) is deliberately OMITTED: every Proxenos sandbox userns maps
        // only id 0 with size 1 (see `single_id_mapping` below), so gid 5 is
        // unmapped and the kernel would reject the mount — the same reason
        // runc drops `gid=5` for rootless. The in-container init is the sole
        // (root) user, so the slave's group ownership is moot. `newinstance`
        // isolates the pty instance to this container; `nosuid`/`noexec`
        // match the hardened default set; `max=` bounds its share of the
        // host's pty pool ([`DEVPTS_MAX_PTYS`]).
        simple_mount(
            "/dev/pts",
            "devpts",
            "devpts",
            &[
                "nosuid",
                "noexec",
                "newinstance",
                "ptmxmode=0666",
                "mode=0620",
                &format!("max={DEVPTS_MAX_PTYS}"),
            ],
        )?,
        // Sized like the Firecracker guest's `/tmp`: half the memory
        // limit. Its pages are charged to the sandbox's memory cgroup and
        // outlive an OOM kill until destroy, so the cap is what `/tmp` can
        // pin of that limit.
        simple_mount(
            "/tmp",
            "tmpfs",
            "tmpfs",
            &[
                "nosuid",
                "nodev",
                "mode=1777",
                &format!(
                    "size={}",
                    super::cmdline::guest_tmp_tmpfs_bytes(spec.limits.memory_bytes)
                ),
            ],
        )?,
        // NB: `/run/proxenos` is NOT a tmpfs here. The `DaemonSocket`
        // mount (translate_mount below) bind-mounts the per-sandbox
        // control DIRECTORY onto `/run/proxenos`, which both creates the
        // mountpoint and exposes `daemon.sock` inside it. A directory
        // bind is used rather than a per-file socket bind because youki
        // 0.6.0 cannot bind-mount a socket (EINVAL). One-shot sandboxes
        // without a `DaemonSocket` mount simply have no `/run/proxenos`.
        //
        // For `DnsAllowList` egress (v1.0/3.4), the shared `egress.sock`
        // surfaces at `/run/proxenos/egress.sock` the same way: it is
        // hard-linked into the per-sandbox control directory in
        // `native_linux` before this directory bind, so no separate
        // socket-file bind (which youki would reject) is emitted here.
        // See `docs/future/0010`.
    ];

    for m in &spec.mounts {
        // `InferenceSocket` emits no OCI mount of its own: the inference
        // UDS is bound inside the per-sandbox control directory, which
        // the `DaemonSocket` directory bind already carries into the
        // guest (the `egress.sock` precedent above) — a second bind onto
        // `/run/proxenos` would collide. Its realization is the listener
        // `native_linux::create` binds when it sees the variant.
        if matches!(m, SbMount::InferenceSocket | SbMount::AgentSocket { .. }) {
            continue;
        }
        mounts.push(translate_mount(m, daemon_socket_path)?);
    }

    Ok(mounts)
}

fn simple_mount(
    destination: &str,
    source: &str,
    typ: &str,
    options: &[&str],
) -> Result<OciMount, SandboxError> {
    MountBuilder::default()
        .destination(PathBuf::from(destination))
        .source(PathBuf::from(source))
        .typ(typ.to_string())
        .options(options.iter().map(|s| s.to_string()).collect::<Vec<_>>())
        .build()
        .map_err(|e| SandboxError::Backend(format!("mount {destination}: {e}")))
}

fn translate_mount(m: &SbMount, daemon_socket_path: &Path) -> Result<OciMount, SandboxError> {
    match m {
        SbMount::Bind {
            host,
            guest,
            readonly,
        } => {
            let mut opts = vec!["bind".to_string(), "rprivate".to_string()];
            if *readonly {
                opts.push("ro".to_string());
            }
            MountBuilder::default()
                .destination(guest.clone())
                .source(host.clone())
                .typ("bind".to_string())
                .options(opts)
                .build()
                .map_err(|e| SandboxError::Backend(format!("bind mount {}: {e}", guest.display())))
        }
        SbMount::Tmpfs { guest, size_bytes } => {
            let opts = vec![
                "nosuid".to_string(),
                "nodev".to_string(),
                format!("size={size_bytes}"),
            ];
            MountBuilder::default()
                .destination(guest.clone())
                .source(PathBuf::from("tmpfs"))
                .typ("tmpfs".to_string())
                .options(opts)
                .build()
                .map_err(|e| SandboxError::Backend(format!("tmpfs mount {}: {e}", guest.display())))
        }
        SbMount::DaemonSocket => {
            // 4.4c-1: expose the daemon's per-sandbox control socket at
            // the canonical `/run/proxenos/daemon.sock`. We bind-mount the
            // socket's PARENT DIRECTORY (not the socket file) onto
            // `/run/proxenos`: youki 0.6.0 routes a socket bind source to
            // directory-creation and then bind-mounts the socket onto a
            // dir, which the kernel rejects (EINVAL). A directory bind has
            // no such problem and the `daemon.sock` inside surfaces at the
            // canonical path. The bind both creates the `/run/proxenos`
            // mountpoint and carries the socket in.
            let dir = daemon_socket_path.parent().ok_or_else(|| {
                SandboxError::Backend("daemon socket path has no parent directory".into())
            })?;
            MountBuilder::default()
                .destination(PathBuf::from("/run/proxenos"))
                .source(dir.to_path_buf())
                .typ("bind".to_string())
                // Read-only: in-sandbox code connects to daemon.sock (a
                // socket op, not a filesystem write) but never needs to
                // create or modify files in this directory. Defence in
                // depth against a compromised harness dropping files into
                // the host-side per-sandbox dir.
                .options(
                    ["rbind", "rprivate", "ro"]
                        .iter()
                        .map(|s| s.to_string())
                        .collect::<Vec<_>>(),
                )
                .build()
                .map_err(|e| SandboxError::Backend(format!("daemon socket dir bind-mount: {e}")))
        }
        SbMount::HarnessImage { .. } => Err(SandboxError::FeatureUnsupported(
            "the container tier attaches no harness image; the registry refuses one at create"
                .into(),
        )),
        SbMount::InferenceSocket | SbMount::AgentSocket { .. } => Err(SandboxError::Backend(
            "InferenceSocket/AgentSocket emit no OCI mount (carried by the DaemonSocket \
             directory bind); build_mounts filters them before translation"
                .into(),
        )),
    }
}

/// Linux subtree: namespaces, UID/GID maps, resource limits, masked
/// paths, seccomp profile, cgroups path, rootfs propagation. The
/// seccomp profile lands in 4.4b alongside a Proxenos-controlled
/// cgroup path (`/proxenos/<id>`); landlock is layered on top from
/// the entrypoint binary using the env vars injected by
/// [`derive_env`].
fn build_linux(spec: &SandboxSpec, ctx: &BuildContext<'_>) -> Result<Linux, SandboxError> {
    let mut namespaces: Vec<LinuxNamespace> = vec![
        ns(LinuxNamespaceType::Pid)?,
        ns(LinuxNamespaceType::Mount)?,
        ns(LinuxNamespaceType::Uts)?,
        ns(LinuxNamespaceType::Ipc)?,
        ns(LinuxNamespaceType::Cgroup)?,
        ns(LinuxNamespaceType::User)?,
    ];
    // Network namespace: empty for None/DaemonOnly (the inner ns has
    // only a loopback). Host networking would *omit* this; we
    // already rejected Host above.
    if !matches!(spec.networking, NetworkingMode::Host) {
        namespaces.push(ns(LinuxNamespaceType::Network)?);
    }

    let uid_map = single_id_mapping(0, ctx.host_uid, 1)?;
    let gid_map = single_id_mapping(0, ctx.host_gid, 1)?;

    let resources = build_resources(&spec.limits, super::host_has_cgroup_swap_accounting())?;
    let seccomp_profile = seccomp::default_profile()
        .map_err(|e| SandboxError::Backend(format!("seccomp profile build: {e}")))?;
    // Proxenos cgroup placement. Two driver paths, selected by whether
    // the daemon runs as root (4.4b Decision 2; rootless added per
    // docs/future/0005):
    //
    // - **root** (`host_uid == 0`): an *absolute* path `/proxenos/<id>`.
    //   `libcgroups::create_cgroup_manager` routes any absolute cgroup
    //   path to the cgroup-v2 *cgroupfs* manager, which writes the root
    //   cgroup's `subtree_control` to enable controllers — a root-only
    //   operation. The supervisor reads `/sys/fs/cgroup/proxenos/<id>/
    //   memory.events` to detect OOM. Distinct from libcontainer's
    //   `:youki:<id>` default; switched while pre-release (no state to
    //   migrate).
    //
    // - **rootless** (`host_uid != 0`): a *systemd* `slice:prefix:name`
    //   path `user.slice:proxenos:<id>`. A rootless daemon cannot write
    //   the root `subtree_control`, so the cgroupfs driver fails
    //   (docs/future/0005). `create_cgroup_manager` routes any
    //   *non-absolute* path to the systemd manager, which — over the
    //   per-user session bus (`is_true_root() == false`) — asks
    //   `systemd --user` to create a transient `proxenos-<id>.scope`
    //   under the already-delegated user slice. The real fs path is then
    //   nested under `user@<uid>.service` and is NOT `/proxenos/<id>`, so
    //   the supervisor derives it from `/proc/<init_pid>/cgroup` rather
    //   than assuming a fixed location.
    let cgroups_path = if ctx.host_uid == 0 {
        PathBuf::from(format!("/proxenos/{}", ctx.sandbox_id))
    } else {
        PathBuf::from(format!("user.slice:proxenos:{}", ctx.sandbox_id))
    };

    LinuxBuilder::default()
        .namespaces(namespaces)
        .uid_mappings(vec![uid_map])
        .gid_mappings(vec![gid_map])
        .resources(resources)
        .seccomp(seccomp_profile)
        .cgroups_path(cgroups_path)
        // OCI `rootfsPropagation` is one of the BASE values
        // {shared, slave, private, unbindable}; the recursive `r*`
        // forms belong to per-mount options, not this field. youki
        // 0.6.0 applies `MS_REC` to the root unconditionally and
        // rejects an `r`-prefixed value here
        // (`UnknownRootfsPropagation`), so `private` is the conformant
        // spelling and still yields `MS_REC | MS_PRIVATE` (recursive
        // private) — the intent of the original `rprivate`.
        .rootfs_propagation("private")
        .masked_paths(masked_paths())
        .readonly_paths(readonly_paths())
        .build()
        .map_err(|e| SandboxError::Backend(format!("linux spec: {e}")))
}

fn ns(typ: LinuxNamespaceType) -> Result<LinuxNamespace, SandboxError> {
    LinuxNamespaceBuilder::default()
        .typ(typ)
        .build()
        .map_err(|e| SandboxError::Backend(format!("namespace {typ:?}: {e}")))
}

fn single_id_mapping(
    container_id: u32,
    host_id: u32,
    size: u32,
) -> Result<LinuxIdMapping, SandboxError> {
    LinuxIdMappingBuilder::default()
        .container_id(container_id)
        .host_id(host_id)
        .size(size)
        .build()
        .map_err(|e| SandboxError::Backend(format!("id mapping: {e}")))
}

fn build_resources(
    limits: &ResourceLimits,
    swap_accounting: bool,
) -> Result<LinuxResources, SandboxError> {
    use oci_spec::runtime::{LinuxCpuBuilder, LinuxMemoryBuilder, LinuxPidsBuilder};

    // future/0181: no swap past the memory limit, so the limit caps the
    // sandbox's whole memory and none of it is written to host storage
    // (defense in depth: the untrusted sandbox writes nothing outside itself;
    // the trade-off is tracked in future/0177). OCI `swap` is memory plus
    // swap, so the plain spelling of "none" is `swap == limit`, but
    // libcgroups 0.6.0 turns that into a no-op on both drivers (cgroupfs
    // computes a 0 delta and skips the write; systemd sets no
    // MemorySwapMax), leaving `memory.swap.max` at `max`. One byte over the
    // limit is written as `1` (cgroupfs) or `MemorySwapMax=1` (systemd), and
    // the kernel keeps swap.max in whole pages, so it reads 0 — and, unlike
    // a value written beside systemd, it survives a `daemon-reload`
    // (measured on odin, 2026-10-13).
    // `swap_accounting` is the host probe (`host_has_cgroup_swap_accounting`):
    // without it no cgroup has memory.swap.max, the write would fail the
    // create, and the limit caps RAM only (warned at startup).
    let memory_bytes = limits.memory_bytes as i64;
    let mut memory = LinuxMemoryBuilder::default().limit(memory_bytes);
    if swap_accounting {
        memory = memory.swap(memory_bytes.saturating_add(1));
    }
    let memory = memory
        .build()
        .map_err(|e| SandboxError::Backend(format!("memory limit: {e}")))?;

    // CPU quota: spec.limits.cpu_millicores is "1000 = 1 full core."
    // OCI uses (quota, period) microseconds; default period is 100ms
    // (100_000us). quota_us = millicores * period_us / 1000.
    const PERIOD_US: u64 = 100_000;
    let quota_us = (limits.cpu_millicores as u64).saturating_mul(PERIOD_US) / 1000;
    let cpu = LinuxCpuBuilder::default()
        .period(PERIOD_US)
        .quota(quota_us as i64)
        .build()
        .map_err(|e| SandboxError::Backend(format!("cpu limit: {e}")))?;

    let mut rb = LinuxResourcesBuilder::default();
    rb = rb.memory(memory).cpu(cpu);
    if let Some(pids_max) = limits.pids_max {
        let pids = LinuxPidsBuilder::default()
            .limit(pids_max as i64)
            .build()
            .map_err(|e| SandboxError::Backend(format!("pids limit: {e}")))?;
        rb = rb.pids(pids);
    }
    rb.build()
        .map_err(|e| SandboxError::Backend(format!("resources: {e}")))
}

/// Standard "mask these so a leaky kernel can't expose them" set;
/// matches Docker's defaults.
fn masked_paths() -> Vec<String> {
    [
        "/proc/asound",
        "/proc/acpi",
        "/proc/kcore",
        "/proc/keys",
        "/proc/latency_stats",
        "/proc/timer_list",
        "/proc/timer_stats",
        "/proc/sched_debug",
        "/proc/scsi",
        "/sys/firmware",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Standard "make these read-only inside the container" set.
fn readonly_paths() -> Vec<String> {
    [
        "/proc/bus",
        "/proc/fs",
        "/proc/irq",
        "/proc/sys",
        "/proc/sysrq-trigger",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// First 8 chars of the sandbox UUID for the hostname (UTS
/// namespace). Cosmetic; longer ids won't fit in the kernel's
/// 64-byte HOST_NAME_MAX.
fn short_id(id: &SandboxId) -> String {
    id.to_string().chars().take(8).collect()
}

/// Colon-join a path list for the landlock env-var format. Empty
/// list yields the empty string (entrypoint treats both empty
/// vars as "skip restriction").
fn join_paths_colon(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{ResourceLimits, SandboxKindRequest, WasiFeatures};
    use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
    use std::time::Duration;
    use uuid::Uuid;

    fn fixture_spec() -> SandboxSpec {
        SandboxSpec {
            kind_requested: SandboxKindRequest::Native,
            limits: ResourceLimits {
                memory_bytes: 64 * 1024 * 1024,
                cpu_millicores: 500,
                pids_max: Some(64),
                wall_time: Duration::from_secs(60),
                wasm_fuel: None,
                wasm_epoch_deadline_ms: None,
            },
            mounts: vec![],
            env: vec![],
            networking: NetworkingMode::None,
            wasm_module: None,
            wasi_features: WasiFeatures {
                preopened_dirs: vec![],
                env_vars: vec![],
                allow_wasi_threads: false,
                allow_network: false,
                daemon_host_functions: false,
            },
            label: "test".into(),
            recipe_id: String::new(),
            recipe_content_hash: String::new(),
            name_hint: "fixture".into(),
        }
    }

    fn fixture_ctx<'a>(rootfs: &'a Path, bundle: &'a Path, nonce: &'a str) -> BuildContext<'a> {
        fixture_ctx_egress(rootfs, bundle, nonce, None)
    }

    fn fixture_ctx_egress<'a>(
        rootfs: &'a Path,
        bundle: &'a Path,
        nonce: &'a str,
        egress_socket_path: Option<&'a Path>,
    ) -> BuildContext<'a> {
        BuildContext {
            sandbox_id: SandboxId(Uuid::nil()),
            host_uid: 1000,
            host_gid: 1000,
            rootfs_path: rootfs,
            bundle_path: bundle,
            daemon_socket_path: Path::new("/var/run/proxenos-test.sock"),
            nonce_hex: nonce,
            egress_socket_path,
            inference_wired: false,
        }
    }

    #[test]
    fn agent_environment_requires_a_resolved_directive_and_uses_the_private_control_mount() {
        let rootfs = Path::new("/var/tmp/rootfs");
        let bundle = Path::new("/var/tmp/bundle");
        for capability in [None, Some(proxenos_types::CapabilityId(Uuid::new_v4()))] {
            let mut spec = fixture_spec();
            spec.mounts.push(SbMount::DaemonSocket);
            spec.mounts.push(SbMount::AgentSocket {
                capability_id: capability,
                forward_target_device_uuid: None,
                forward_capability_id: None,
            });
            let oci = build_spec(&spec, fixture_ctx(rootfs, bundle, "nonce"), &[]).unwrap();
            let env = oci.process().as_ref().unwrap().env().as_ref().unwrap();
            assert_eq!(
                env.iter()
                    .filter(|s| s.starts_with("SSH_AUTH_SOCK="))
                    .count(),
                usize::from(capability.is_some())
            );
            if capability.is_some() {
                assert!(env.contains(&"SSH_AUTH_SOCK=/run/proxenos/agent.sock".into()));
            }
            assert!(
                oci.mounts()
                    .as_ref()
                    .unwrap()
                    .iter()
                    .any(|m| m.destination() == Path::new("/run/proxenos"))
            );
        }
    }

    #[test]
    fn build_spec_produces_valid_minimal_spec() {
        let spec = fixture_spec();
        let rootfs = Path::new("/var/tmp/fake-rootfs");
        let bundle = Path::new("/var/tmp/fake-bundle");
        let nonce = "0".repeat(64);
        let oci = build_spec(&spec, fixture_ctx(rootfs, bundle, &nonce), &[]).unwrap();
        // Root path matches.
        assert_eq!(oci.root().as_ref().unwrap().path(), rootfs);
        // Rootless fixture (host_uid 1000): youki's `root.readonly` remount
        // would EPERM on a locked-flag source, so it stays off and the
        // rootfs is read-only by a recursive `ro` bind onto `/`, which must
        // be the LAST mount (future/0277). A root daemon uses
        // `root.readonly` and gets no such bind — checked below.
        assert_eq!(oci.root().as_ref().unwrap().readonly(), Some(false));
        let rootfs_binds = |oci: &oci_spec::runtime::Spec| {
            oci.mounts()
                .as_ref()
                .unwrap()
                .iter()
                .enumerate()
                .filter(|(_, m)| m.destination() == Path::new("/"))
                .map(|(i, m)| (i, m.clone()))
                .collect::<Vec<_>>()
        };
        let binds = rootfs_binds(&oci);
        assert_eq!(binds.len(), 1, "one rootfs bind: {binds:?}");
        let (index, bind) = &binds[0];
        assert_eq!(*index, oci.mounts().as_ref().unwrap().len() - 1);
        assert_eq!(bind.source().as_deref(), Some(rootfs));
        assert_eq!(bind.typ().as_deref(), Some("bind"));
        assert_eq!(
            bind.options().as_deref(),
            Some(&["rbind".to_string(), "ro".to_string()][..])
        );
        let mut root_ctx = fixture_ctx(rootfs, bundle, &nonce);
        root_ctx.host_uid = 0;
        let oci_root = build_spec(&spec, root_ctx, &[]).unwrap();
        assert_eq!(oci_root.root().as_ref().unwrap().readonly(), Some(true));
        assert!(rootfs_binds(&oci_root).is_empty());
        // Process default argv is the entrypoint binary.
        let argv = oci.process().as_ref().unwrap().args().as_ref().unwrap();
        assert_eq!(argv[0], "/usr/local/bin/proxenos-agent-entrypoint");
        assert_eq!(argv[1], "--daemon");
        // No-new-privileges is on.
        assert_eq!(
            oci.process().as_ref().unwrap().no_new_privileges(),
            Some(true)
        );
        // User namespace is in the namespace list.
        let nses = oci.linux().as_ref().unwrap().namespaces().as_ref().unwrap();
        assert!(nses.iter().any(|n| n.typ() == LinuxNamespaceType::User));
        assert!(nses.iter().any(|n| n.typ() == LinuxNamespaceType::Network));
        // Memory limit propagates.
        let mem = oci
            .linux()
            .as_ref()
            .unwrap()
            .resources()
            .as_ref()
            .unwrap()
            .memory()
            .as_ref()
            .unwrap();
        assert_eq!(mem.limit(), Some(64 * 1024 * 1024));
    }

    /// future/0181: one byte of swap over the limit (which the kernel keeps
    /// as zero pages) where the host accounts swap per cgroup, and no swap
    /// setting at all where it does not (the write would fail the create).
    #[test]
    fn the_swap_ceiling_follows_the_hosts_swap_accounting() {
        let limits = fixture_spec().limits;
        let mem = |accounting| {
            build_resources(&limits, accounting)
                .unwrap()
                .memory()
                .unwrap()
        };
        assert_eq!(mem(true).swap(), Some(64 * 1024 * 1024 + 1));
        assert_eq!(mem(true).limit(), Some(64 * 1024 * 1024));
        assert_eq!(mem(false).swap(), None);
        assert_eq!(mem(false).limit(), Some(64 * 1024 * 1024));
    }

    /// The probe over fake cgroup trees: a memory-enabled cgroup is evidence
    /// (present or absent); without one the kernel's signals presume the
    /// answer, uncached; and the no-evidence to evidence transition (the
    /// first sandbox's cgroup appearing) changes a presumed answer.
    #[test]
    fn the_swap_accounting_probe_reads_a_memory_enabled_cgroup() {
        use super::super::{SwapAccounting::*, swap_accounting};
        let tree = |files: &[&str]| {
            let root = tempfile::TempDir::new().unwrap();
            std::fs::create_dir(root.path().join("init.scope")).unwrap();
            let slice = root.path().join("user.slice");
            std::fs::create_dir(&slice).unwrap();
            for f in files {
                std::fs::write(slice.join(f), "max\n").unwrap();
            }
            root
        };
        let boot = "BOOT_IMAGE=/vmlinuz root=/dev/vda ro";
        let present = tree(&["memory.max", "memory.swap.max"]);
        assert_eq!(swap_accounting(present.path(), boot, true), Evidence(true));
        let absent = tree(&["memory.max"]);
        assert_eq!(swap_accounting(absent.path(), boot, true), Evidence(false));
        // No evidence: the kernel's signals decide, presumed.
        let none = tree(&["pids.max"]);
        assert_eq!(swap_accounting(none.path(), boot, true), Presumed(true));
        assert_eq!(
            swap_accounting(none.path(), "root=/dev/vda swapaccount=0", true),
            Presumed(false)
        );
        assert_eq!(
            swap_accounting(none.path(), "cgroup.memory=nosocket,noswap ro", true),
            Presumed(false)
        );
        assert_eq!(swap_accounting(none.path(), boot, false), Presumed(false));
        assert_eq!(
            swap_accounting(std::path::Path::new("/nonexistent/cgroup"), boot, true),
            Presumed(true)
        );
        // The first sandbox's cgroup appears (root mode: /proxenos with the
        // memory controller): evidence replaces the presumption.
        let proxenos = none.path().join("proxenos");
        std::fs::create_dir(&proxenos).unwrap();
        std::fs::write(proxenos.join("memory.max"), "max\n").unwrap();
        assert_eq!(swap_accounting(none.path(), boot, true), Evidence(false));
    }

    /// A host presumed to account swap that later shows it does not (the
    /// wrong-presumption host: the startup WARN saw a presumed `true`) WARNs
    /// when that evidence is cached; a presumed answer neither caches nor
    /// WARNs, and evidence of accounting does not WARN.
    #[test]
    fn evidence_of_no_swap_accounting_warns_when_it_lands() {
        use super::super::{cached_swap_accounting, swap_accounting};
        use std::sync::{Once, OnceLock};
        let boot = "root=/dev/vda ro";
        let root = tempfile::TempDir::new().unwrap();
        let (cache, warned) = (OnceLock::new(), Once::new());
        let probe = || swap_accounting(root.path(), boot, true);
        assert!(cached_swap_accounting(&cache, &warned, probe));
        assert!(!warned.is_completed(), "a presumption does not warn");
        assert_eq!(cache.get(), None, "a presumption is not cached");
        // The failed first create leaves its memory-enabled parent behind.
        let proxenos = root.path().join("proxenos");
        std::fs::create_dir(&proxenos).unwrap();
        std::fs::write(proxenos.join("memory.max"), "max\n").unwrap();
        assert!(!cached_swap_accounting(&cache, &warned, probe));
        assert!(warned.is_completed(), "evidence of no accounting warns");
        assert_eq!(cache.get(), Some(&false));
        assert!(!cached_swap_accounting(&cache, &warned, || {
            unreachable!("a cached answer does not probe")
        }));

        std::fs::write(proxenos.join("memory.swap.max"), "max\n").unwrap();
        let (cache, warned) = (OnceLock::new(), Once::new());
        assert!(cached_swap_accounting(&cache, &warned, probe));
        assert!(
            !warned.is_completed(),
            "evidence of accounting does not warn"
        );
    }

    /// The create-failure note appears only when a swap ceiling was written
    /// and the host now shows no swap accounting.
    #[test]
    fn the_presumed_swap_note_names_only_a_written_swap_ceiling_proved_unaccounted() {
        use super::super::presumed_swap_note as note;
        assert!(note(true, false).contains("presumed"));
        assert!(note(true, false).contains("retry"));
        assert_eq!(note(true, true), "");
        assert_eq!(note(false, false), "");
        assert_eq!(note(false, true), "");
    }

    #[test]
    fn host_networking_is_rejected() {
        let mut spec = fixture_spec();
        spec.networking = NetworkingMode::Host;
        let rootfs = Path::new("/x");
        let bundle = Path::new("/y");
        let err = build_spec(&spec, fixture_ctx(rootfs, bundle, &"0".repeat(64)), &[])
            .expect_err("Host networking should be rejected");
        match err {
            SandboxError::FeatureUnsupported(msg) => {
                assert!(msg.contains("Host"), "msg={msg}");
            }
            other => panic!("expected FeatureUnsupported, got {other:?}"),
        }
    }

    #[test]
    fn build_spec_includes_seccomp_section() {
        let spec = fixture_spec();
        let rootfs = Path::new("/var/tmp/fake-rootfs");
        let bundle = Path::new("/var/tmp/fake-bundle");
        let oci = build_spec(&spec, fixture_ctx(rootfs, bundle, &"0".repeat(64)), &[]).unwrap();
        let linux = oci.linux().as_ref().expect("linux section present");
        let seccomp = linux.seccomp().as_ref().expect("seccomp set");
        // Default action must be EPERM (allow-list profile).
        use oci_spec::runtime::LinuxSeccompAction;
        assert!(matches!(
            seccomp.default_action(),
            LinuxSeccompAction::ScmpActErrno
        ));
        // The allow rule must contain `read` and `mmap`.
        let allowed: Vec<String> = seccomp
            .syscalls()
            .as_ref()
            .unwrap()
            .iter()
            .filter(|r| matches!(r.action(), LinuxSeccompAction::ScmpActAllow))
            .flat_map(|r| r.names().iter().cloned())
            .collect();
        assert!(allowed.iter().any(|n| n == "read"));
        assert!(allowed.iter().any(|n| n == "mmap"));
    }

    #[test]
    fn build_spec_includes_devpts_mount_for_pty() {
        // v1.0/8.1 PTY attach: the agent's `openpty` opens `/dev/ptmx`
        // (which libcontainer unconditionally symlinks to `pts/ptmx`) and
        // the slave `/dev/pts/<n>`, so the spec MUST carry a `/dev/pts`
        // devpts mount or the symlink dangles and the open is ENOENT.
        // Pinned after the youki PTY live twin caught the omission (the
        // AVF guest had devpts from its VM boot; the container did not).
        let spec = fixture_spec();
        let oci = build_spec(
            &spec,
            fixture_ctx(Path::new("/x"), Path::new("/y"), &"0".repeat(64)),
            &[],
        )
        .unwrap();
        let pts = oci
            .mounts()
            .as_ref()
            .unwrap()
            .iter()
            .find(|m| m.destination() == Path::new("/dev/pts"))
            .expect("/dev/pts devpts mount present for PTY support");
        assert_eq!(pts.typ().as_deref(), Some("devpts"));
        let opts = pts.options().as_ref().expect("devpts options set");
        assert!(
            opts.iter().any(|o| o == "newinstance"),
            "newinstance isolates the pty instance: {opts:?}"
        );
        assert!(
            opts.iter().any(|o| o == "ptmxmode=0666"),
            "ptmxmode set so the instance ptmx is openable: {opts:?}"
        );
        // gid=5 must NOT appear: the single-id userns (size 1) leaves the
        // host `tty` gid unmapped, so the kernel would reject the mount.
        assert!(
            !opts.iter().any(|o| o.starts_with("gid=")),
            "gid must be omitted (unmapped in the single-id userns): {opts:?}"
        );
        // Its share of the host's pty pool is bounded.
        assert!(
            opts.iter().any(|o| o == "max=256"),
            "devpts max= bounds the instance: {opts:?}"
        );
    }

    /// The OCI `/tmp` tmpfs is sized at half the memory limit, as the
    /// Firecracker guest's is, and keeps nosuid/nodev.
    #[test]
    fn build_spec_sizes_tmp_at_half_the_memory_limit() {
        let spec = fixture_spec();
        let oci = build_spec(
            &spec,
            fixture_ctx(Path::new("/x"), Path::new("/y"), &"0".repeat(64)),
            &[],
        )
        .unwrap();
        let tmp = oci
            .mounts()
            .as_ref()
            .unwrap()
            .iter()
            .find(|m| m.destination() == Path::new("/tmp"))
            .expect("/tmp tmpfs present");
        let opts = tmp.options().as_ref().expect("/tmp options set");
        let half = (spec.limits.memory_bytes / 2).to_string();
        assert!(
            opts.iter()
                .any(|o| o.strip_prefix("size=") == Some(half.as_str())),
            "size= half the memory limit: {opts:?}"
        );
        for want in ["nosuid", "nodev"] {
            assert!(opts.iter().any(|o| o == want), "{want}: {opts:?}");
        }
    }

    #[test]
    fn build_spec_sets_proxenos_cgroups_path() {
        let spec = fixture_spec();
        let rootfs = Path::new("/x");
        let bundle = Path::new("/y");
        let nonce = "0".repeat(64);

        // Rootless daemon (host_uid != 0): a non-absolute systemd
        // `slice:prefix:name` path, so `create_cgroup_manager` selects
        // the systemd (session-bus) manager rather than the cgroupfs
        // driver that can't write the root subtree_control
        // (docs/future/0005).
        let oci = build_spec(&spec, fixture_ctx(rootfs, bundle, &nonce), &[]).unwrap();
        let path = oci
            .linux()
            .as_ref()
            .unwrap()
            .cgroups_path()
            .as_ref()
            .expect("cgroups_path set");
        assert_eq!(
            path.to_string_lossy(),
            "user.slice:proxenos:00000000-0000-0000-0000-000000000000",
            "rootless: expected a systemd slice path, got {}",
            path.display()
        );

        // Root daemon (host_uid == 0): the absolute cgroupfs path
        // `/proxenos/<id>` (unchanged from 4.4b).
        let mut root_ctx = fixture_ctx(rootfs, bundle, &nonce);
        root_ctx.host_uid = 0;
        let oci = build_spec(&spec, root_ctx, &[]).unwrap();
        let path = oci
            .linux()
            .as_ref()
            .unwrap()
            .cgroups_path()
            .as_ref()
            .expect("cgroups_path set");
        assert!(
            path.to_string_lossy().starts_with("/proxenos/"),
            "root: expected /proxenos/<id> prefix, got {}",
            path.display()
        );
    }

    #[test]
    fn build_spec_injects_landlock_env_vars() {
        let spec = fixture_spec();
        let rootfs = Path::new("/x");
        let bundle = Path::new("/y");
        let oci = build_spec(&spec, fixture_ctx(rootfs, bundle, &"0".repeat(64)), &[]).unwrap();
        let env = oci
            .process()
            .as_ref()
            .unwrap()
            .env()
            .as_ref()
            .expect("env set");
        let ro = env
            .iter()
            .find(|e| e.starts_with("PROXENOS_LANDLOCK_RO_PATHS="))
            .expect("RO_PATHS env present");
        // Empty mount list still produces the rootfs `/` ro path.
        assert_eq!(ro, "PROXENOS_LANDLOCK_RO_PATHS=/");
        let rw = env
            .iter()
            .find(|e| e.starts_with("PROXENOS_LANDLOCK_RW_PATHS="))
            .expect("RW_PATHS env present");
        // The OCI spec's own `/tmp` tmpfs (landlock::compute_paths).
        assert_eq!(rw, "PROXENOS_LANDLOCK_RW_PATHS=/tmp");
    }

    /// A spec env entry naming a Landlock variable cannot empty the ruleset:
    /// the daemon's entries come AFTER the spec's, and youki collapses the
    /// process env into a map where the LAST duplicate wins (libcontainer
    /// 0.6.0 `process/init/context.rs`, `parse_env(..).collect()`). This pins
    /// the ordering half; the entrypoint skips Landlock only when BOTH lists
    /// are empty.
    #[test]
    fn a_spec_env_landlock_entry_is_overridden_by_the_daemons() {
        let spec = fixture_spec();
        let spec_env = [
            "PROXENOS_LANDLOCK_RO_PATHS=".to_string(),
            "PROXENOS_LANDLOCK_RW_PATHS=/".to_string(),
            "PROXENOS_LANDLOCK_REQUIRED=0".to_string(),
        ];
        let oci = build_spec(
            &spec,
            fixture_ctx(Path::new("/x"), Path::new("/y"), &"0".repeat(64)),
            &spec_env,
        )
        .unwrap();
        let env = oci.process().as_ref().unwrap().env().as_ref().unwrap();
        let last = |key: &str| {
            env.iter()
                .rev()
                .find(|e| e.starts_with(key))
                .cloned()
                .unwrap()
        };
        assert_eq!(
            last("PROXENOS_LANDLOCK_RO_PATHS="),
            "PROXENOS_LANDLOCK_RO_PATHS=/"
        );
        assert_eq!(
            last("PROXENOS_LANDLOCK_RW_PATHS="),
            "PROXENOS_LANDLOCK_RW_PATHS=/tmp"
        );
        assert_eq!(
            last("PROXENOS_LANDLOCK_REQUIRED="),
            "PROXENOS_LANDLOCK_REQUIRED=1"
        );
    }

    /// Only a rootless spec asks the entrypoint to refuse a non-enforcing
    /// Landlock on a read-only rootfs (operator, 2026-10-18): a root
    /// daemon's spec, like the VM tiers' cmdline, never carries it.
    #[test]
    fn only_a_rootless_spec_requires_landlock() {
        let nonce = "0".repeat(64);
        let required = |host_uid: u32| {
            let mut ctx = fixture_ctx(Path::new("/x"), Path::new("/y"), &nonce);
            ctx.host_uid = host_uid;
            let oci = build_spec(&fixture_spec(), ctx, &[]).unwrap();
            oci.process()
                .as_ref()
                .unwrap()
                .env()
                .as_ref()
                .unwrap()
                .iter()
                .filter(|e| e.starts_with("PROXENOS_LANDLOCK_REQUIRED="))
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(required(1000), ["PROXENOS_LANDLOCK_REQUIRED=1"]);
        assert!(required(0).is_empty());
    }

    // -- v1.0/3.4: egress proxy-env injection --
    //
    // The egress socket no longer rides in as its own spec mount (youki
    // 0.6.0 can't bind a socket file); it is hard-linked into the
    // per-sandbox control dir in `native_linux` and surfaces via the
    // `/run/proxenos` directory bind. So at the `oci_spec` layer the
    // only `DnsAllowList`-specific output is the proxy env.

    fn dns_allow_list_mode() -> NetworkingMode {
        NetworkingMode::DnsAllowList(
            NetworkPolicy::new(
                vec![
                    AllowedDestination::new(
                        DnsHostPattern::parse("api.github.com").unwrap(),
                        vec![],
                        vec![Protocol::Https],
                    )
                    .unwrap(),
                ],
                false,
                false,
                None,
            )
            .unwrap(),
        )
    }

    fn env_has(oci: &Spec, needle: &str) -> bool {
        oci.process()
            .as_ref()
            .and_then(|p| p.env().as_ref())
            .map(|env| env.iter().any(|e| e == needle))
            .unwrap_or(false)
    }

    #[test]
    fn dns_allow_list_with_egress_injects_proxy_env() {
        let mut spec = fixture_spec();
        spec.networking = dns_allow_list_mode();
        let egress = Path::new("/run/proxenos-host/egress.sock");
        let oci = build_spec(
            &spec,
            fixture_ctx_egress(
                Path::new("/x"),
                Path::new("/y"),
                &"0".repeat(64),
                Some(egress),
            ),
            &[],
        )
        .unwrap();
        // The egress socket rides in via the `/run/proxenos` directory
        // bind (hard-linked in native_linux), not its own spec mount —
        // so the only DnsAllowList-specific spec output here is the env.
        assert!(env_has(&oci, "PROXENOS_EGRESS_PROXY=127.0.0.2:3128"));
        assert!(env_has(&oci, "http_proxy=http://127.0.0.2:3128"));
        assert!(env_has(&oci, "https_proxy=http://127.0.0.2:3128"));
        assert!(env_has(&oci, "HTTP_PROXY=http://127.0.0.2:3128"));
        assert!(env_has(&oci, "HTTPS_PROXY=http://127.0.0.2:3128"));
        // Loopback targets bypass the relay — load-bearing for the brokered
        // inference pump (live-found at the 7.4 AVF flagship: a proxied
        // loopback request dies as a non-CONNECT 400 at the egress proxy).
        assert!(env_has(&oci, "NO_PROXY=localhost,127.0.0.1,::1"));
        assert!(env_has(&oci, "no_proxy=localhost,127.0.0.1,::1"));
        // Node's built-in fetch and Yarn 4 read neither spelling above.
        assert!(env_has(&oci, "NODE_USE_ENV_PROXY=1"));
        assert!(env_has(&oci, "YARN_HTTPS_PROXY=http://127.0.0.2:3128"));
    }

    /// The container tier's twin of the cmdline rule: a recipe-set client
    /// proxy var keeps its value, with no second entry.
    #[test]
    fn a_recipe_set_client_proxy_var_wins_once() {
        let mut spec = fixture_spec();
        spec.networking = dns_allow_list_mode();
        let set = [
            ("NODE_USE_ENV_PROXY", "0"),
            ("YARN_HTTPS_PROXY", "http://x:1"),
        ];
        for (name, value) in set {
            spec.env.push(crate::spec::EnvEntry {
                name: name.into(),
                value: crate::spec::EnvValue::Literal(value.into()),
            });
        }
        let resolved: Vec<String> = set.iter().map(|(n, v)| format!("{n}={v}")).collect();
        let oci = build_spec(
            &spec,
            fixture_ctx_egress(
                Path::new("/x"),
                Path::new("/y"),
                &"0".repeat(64),
                Some(Path::new("/run/proxenos-host/egress.sock")),
            ),
            &resolved,
        )
        .unwrap();
        let env = oci.process().as_ref().unwrap().env().as_ref().unwrap();
        for (name, value) in set {
            let hits: Vec<&String> = env
                .iter()
                .filter(|e| e.starts_with(&format!("{name}=")))
                .collect();
            assert_eq!(hits, [&format!("{name}={value}")], "{name}");
        }
    }

    #[test]
    fn dns_allow_list_netns_is_empty_like_daemon_only() {
        // v1.0/3.6 (reconciled): a `DnsAllowList` sandbox has no ambient
        // network — it runs in the *same* empty network namespace as
        // `DaemonOnly` (no veth, no NAT; the sole off-box path is the
        // in-guest HTTPS_PROXY relay → the daemon egress proxy). At the
        // OCI-spec layer that means the namespace set is identical between
        // the two modes; egress is purely the proxy env + the relay, never
        // a netns change. Locks the reconciled invariant against a
        // regression that re-introduces veth/ambient networking for
        // `DnsAllowList`. See `docs/architecture/invariants.md`.
        let rootfs = Path::new("/x");
        let bundle = Path::new("/y");
        let nonce = "0".repeat(64);
        let build = |mode: NetworkingMode, egress: Option<&Path>| {
            let mut spec = fixture_spec();
            spec.networking = mode;
            build_spec(
                &spec,
                fixture_ctx_egress(rootfs, bundle, &nonce, egress),
                &[],
            )
            .unwrap()
        };
        let ns_set = |oci: &Spec| -> std::collections::BTreeSet<String> {
            oci.linux()
                .as_ref()
                .unwrap()
                .namespaces()
                .as_ref()
                .unwrap()
                .iter()
                .map(|n| format!("{:?}", n.typ()))
                .collect()
        };

        let oci_daemon = build(NetworkingMode::DaemonOnly, None);
        let oci_dns = build(
            dns_allow_list_mode(),
            Some(Path::new("/run/proxenos-host/egress.sock")),
        );

        // The empty network namespace is present for DnsAllowList...
        assert!(
            oci_dns
                .linux()
                .as_ref()
                .unwrap()
                .namespaces()
                .as_ref()
                .unwrap()
                .iter()
                .any(|n| n.typ() == LinuxNamespaceType::Network),
            "DnsAllowList must run in its own (empty) network namespace"
        );
        // ...and the namespace set is identical to DaemonOnly's — no
        // networking-namespace trickery (no host-ns sharing, no extra ns).
        assert_eq!(
            ns_set(&oci_dns),
            ns_set(&oci_daemon),
            "DnsAllowList netns posture must match DaemonOnly (empty netns)"
        );
    }

    #[test]
    fn inference_socket_injects_env_and_no_extra_mount() {
        // v1.0/phase-7: the InferenceSocket directive injects the pump
        // env iff the sink is wired, and emits NO OCI mount of its own —
        // the socket rides the DaemonSocket directory bind (the
        // egress.sock carry).
        let mut spec = fixture_spec();
        spec.mounts = vec![SbMount::DaemonSocket, SbMount::InferenceSocket];
        let nonce = "0".repeat(64);
        let mut ctx = fixture_ctx(Path::new("/x"), Path::new("/y"), &nonce);
        ctx.inference_wired = true;
        let oci = build_spec(&spec, ctx, &[]).unwrap();
        assert!(env_has(
            &oci,
            &format!(
                "{}={}",
                crate::inference::INFERENCE_LISTEN_ENV,
                crate::inference::INFERENCE_GUEST_ADDR
            )
        ));
        let run_proxenos_mounts = oci
            .mounts()
            .as_ref()
            .unwrap()
            .iter()
            .filter(|m| m.destination() == Path::new("/run/proxenos"))
            .count();
        assert_eq!(
            run_proxenos_mounts, 1,
            "exactly the DaemonSocket directory bind — InferenceSocket adds none"
        );
    }

    #[test]
    fn inference_socket_without_wired_sink_injects_nothing() {
        // Fail-closed: directive present but no sink wired ⇒ no pump env
        // (and native_linux binds no inference socket).
        let mut spec = fixture_spec();
        spec.mounts = vec![SbMount::DaemonSocket, SbMount::InferenceSocket];
        let oci = build_spec(
            &spec,
            fixture_ctx(Path::new("/x"), Path::new("/y"), &"0".repeat(64)),
            &[],
        )
        .unwrap();
        assert!(!env_has(
            &oci,
            &format!(
                "{}={}",
                crate::inference::INFERENCE_LISTEN_ENV,
                crate::inference::INFERENCE_GUEST_ADDR
            )
        ));
    }

    #[test]
    fn dns_allow_list_without_wired_egress_injects_nothing() {
        // No egress proxy wired (None) -> fail-closed: the proxy env is
        // not injected (and native_linux hard-links no socket).
        let mut spec = fixture_spec();
        spec.networking = dns_allow_list_mode();
        let oci = build_spec(
            &spec,
            fixture_ctx_egress(Path::new("/x"), Path::new("/y"), &"0".repeat(64), None),
            &[],
        )
        .unwrap();
        assert!(!env_has(&oci, "PROXENOS_EGRESS_PROXY=127.0.0.2:3128"));
    }

    #[test]
    fn non_dns_modes_never_inject_egress() {
        let egress = Path::new("/run/proxenos-host/egress.sock");
        for mode in [NetworkingMode::None, NetworkingMode::DaemonOnly] {
            let mut spec = fixture_spec();
            spec.networking = mode;
            let oci = build_spec(
                &spec,
                fixture_ctx_egress(
                    Path::new("/x"),
                    Path::new("/y"),
                    &"0".repeat(64),
                    Some(egress),
                ),
                &[],
            )
            .unwrap();
            assert!(!env_has(&oci, "PROXENOS_EGRESS_PROXY=127.0.0.2:3128"));
        }
    }

    #[test]
    fn dns_allow_list_init_gets_only_net_admin_others_capless() {
        // v1.0/3.4: a DnsAllowList init WITH a wired egress proxy is granted
        // CAP_NET_ADMIN to bring `lo` up at startup (the entrypoint drops it
        // immediately after). The grant lands in bounding/permitted/effective
        // ONLY — never inheritable/ambient — so exec'd harness children never
        // inherit it. Every other sandbox stays fully capless, INCLUDING a
        // DnsAllowList sandbox without a wired proxy (the fail-closed case):
        // the grant gate matches the env-injection gate, so the cap is never
        // granted to an init that wouldn't go on to drop it.
        let caps_of = |mode: NetworkingMode, egress: Option<&Path>| -> LinuxCapabilities {
            let mut spec = fixture_spec();
            spec.networking = mode;
            let oci = build_spec(
                &spec,
                fixture_ctx_egress(Path::new("/x"), Path::new("/y"), &"0".repeat(64), egress),
                &[],
            )
            .unwrap();
            oci.process()
                .as_ref()
                .unwrap()
                .capabilities()
                .clone()
                .unwrap()
        };
        let wired = Some(Path::new("/run/proxenos-host/egress.sock"));
        let is_empty = |s: &Option<HashSet<Capability>>| s.as_ref().is_none_or(|s| s.is_empty());
        let only_net_admin = |s: &Option<HashSet<Capability>>| {
            s.as_ref()
                .is_some_and(|s| s.len() == 1 && s.contains(&Capability::NetAdmin))
        };
        let assert_capless = |c: &LinuxCapabilities, what: &str| {
            assert!(is_empty(c.bounding()), "{what} bounding must be empty");
            assert!(is_empty(c.effective()), "{what} effective must be empty");
            assert!(is_empty(c.permitted()), "{what} permitted must be empty");
            assert!(
                is_empty(c.inheritable()),
                "{what} inheritable must be empty"
            );
            assert!(is_empty(c.ambient()), "{what} ambient must be empty");
        };

        // Non-egress modes: capless whether or not an egress proxy is wired.
        for mode in [NetworkingMode::None, NetworkingMode::DaemonOnly] {
            assert_capless(&caps_of(mode.clone(), wired), "non-egress");
            assert_capless(&caps_of(mode, None), "non-egress");
        }

        // DnsAllowList WITHOUT a wired proxy (fail-closed): still capless —
        // the cap is granted iff the entrypoint will drop it.
        assert_capless(
            &caps_of(dns_allow_list_mode(), None),
            "unwired DnsAllowList",
        );

        // DnsAllowList WITH a wired proxy: exactly CAP_NET_ADMIN, and only in
        // bounding/permitted/effective.
        let c = caps_of(dns_allow_list_mode(), wired);
        assert!(only_net_admin(c.bounding()), "egress bounding = NET_ADMIN");
        assert!(
            only_net_admin(c.effective()),
            "egress effective = NET_ADMIN"
        );
        assert!(
            only_net_admin(c.permitted()),
            "egress permitted = NET_ADMIN"
        );
        assert!(
            is_empty(c.inheritable()),
            "egress inheritable must be empty"
        );
        assert!(is_empty(c.ambient()), "egress ambient must be empty");
    }
}
