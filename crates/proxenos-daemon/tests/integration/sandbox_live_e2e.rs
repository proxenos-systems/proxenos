// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Milestone 4.9 LIVE end-to-end test: drive the full sandbox lifecycle
//! (`create -> exec -> destroy`) and the flagship security scenarios
//! through the host-facing IPC RPCs against a real `proxd` subprocess
//! that creates a REAL native-Linux container.
//!
//! This complements the hermetic `sandbox_e2e.rs` (capability / error /
//! ownership wiring with no live container) and the backend-level
//! `proxenos-sandbox/tests/native_linux.rs` (drives the backend directly,
//! bypassing the IPC / dispatch / capability wire). 4.9 is the only test
//! that proves the WHOLE stack live, through the daemon.
//!
//! The backend-neutral harness (the `proxd` subprocess driver + the IPC /
//! credential / spec helpers) lives in `tests/common/mod.rs`, shared with the
//! macOS AVF analogue `sandbox_live_e2e_macos.rs`. Only the Linux-specific
//! bits stay here: kernel-feature gating, the static-musl `seccomp-probe`
//! fixture, and the `/proc`-based liveness check.
//!
//! Gating: needs cgroup v2 + unprivileged user namespaces (kernel
//! features) AND a `proxd` whose embedded base image is non-empty. `proxd`
//! embeds the base image at BUILD time (`base_image.rs`'s `include_bytes!`),
//! so the proxd binary used here is only useful if it was *built* with the
//! image present (a host build, or `PROXENOS_PREBUILT_BASE_IMAGE` set). When
//! the embedded image is empty (or cgroups/systemd are unavailable),
//! `SandboxCreate` fails and the test self-skips with a clear message, so
//! `cargo test --workspace` stays green on unprivileged / no-image CI.
//! `live_fc_shares_a_folder_through_a_system_link_and_refuses_a_users_link` is
//! the exception: it makes a Firecracker micro-VM and needs that tier instead.
//!
//! The spawned `proxd` runs as the test process's (non-root) uid, so it
//! exercises the rootless path (systemd user cgroup manager) — see
//! docs/decisions/0008. The entrypoint's "peer closed or recv error" line
//! under `--nocapture` is expected teardown noise, not a failure.

#![cfg(target_os = "linux")]

// The host-door leg writes a `[mesh]` table, which a mesh-less proxd refuses.
#[cfg(feature = "mesh")]
mod host_door;

use crate::common::*;
use anyhow::{Context, Result, anyhow};
use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery};
use proxenos_capabilities::{CapabilityGrant, CredentialOperation, encode_grant};
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use proxenos_proto::sandbox as sbx;
use proxenos_types::CredentialId;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::TempDir;
use uuid::Uuid;

// =============================================================================
// Gating (Linux-only): `common::kernel_skip_reason` (the host_posture::classify
// refusals the backend's create would return); the base-image availability is
// probed by the first live
// `SandboxCreate` instead (see `common::create_live`).
// =============================================================================

// =============================================================================
// Test A — happy-path lifecycle (create -> exec(credential+workspace) ->
// destroy), with the handle.used/calling_sandbox audit + cleanup asserts.
// =============================================================================

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_happy_path_create_exec_destroy() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_happy_path_create_exec_destroy: {reason}");
        return Ok(());
    }

    // Host workspace with a known file.
    let workspace = TempDir::new()?;
    let file_bytes = b"proxenos-live-e2e-workspace-payload\n";
    std::fs::write(workspace.path().join("data.txt"), file_bytes)?;

    // The secret + its sha256, so the in-guest /bin/sh compares the EXACT
    // value without ever echoing it to stdout.
    let secret = b"s3cr3t-live-e2e-value";
    let secret_hash = sha256_hex(secret);

    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;

    let open = open_session(&mut d).await?;
    assert_eq!(open.bindings[0].role_id, "owner");
    let sandbox_id; // captured for the audit assert after shutdown

    {
        // Resolve the owner's seeded caps; CredentialUse is NOT seeded, so mint it.
        let caps = list_capabilities(&mut d, "session").await?;
        let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;
        let manage_cap = find_cap(&caps, "credential_manage")?;

        // Enroll a credential, mint a CredentialUse cap covering it, issue a handle.
        let credential_id = enroll_credential(&mut d, secret, &manage_cap).await?;
        let cred_uuid = Uuid::parse_str(&credential_id).context("credential_id is a UUID")?;
        let use_grant = CapabilityGrant::CredentialUse {
            credential_ids: vec![CredentialId(cred_uuid)],
            operations: vec![CredentialOperation::EnvInject(SECRET_ENV.into())],
        };
        let use_cap = issue_capability(&mut d, &encode_grant(&use_grant), "live-cred-use").await?;
        let handle_id = issue_handle(
            &mut d,
            &credential_id,
            vec![format!("env_inject:{SECRET_ENV}")],
            &use_cap,
        )
        .await?;

        // Create the sandbox (RO workspace + credential env + daemon socket).
        let spec = live_spec_with_credential(workspace.path(), &handle_id);
        let created = match sandbox_create(&mut d, &spec, &lifecycle_cap, "").await {
            Ok(c) => c,
            Err(e) => {
                // No embedded image / no cgroups / no systemd-user -> self-skip.
                defer_live_sandbox(
                    "live_happy_path_create_exec_destroy",
                    &format!(
                        "SandboxCreate failed (proxd likely built without an embedded base \
                         image, or no cgroups/systemd here): {e}"
                    ),
                );
                return Ok(());
            }
        };
        sandbox_id = created.sandbox_id.clone();
        assert_eq!(created.kind, "native_linux");

        // Mint a SandboxExec cap naming this sandbox. The dispatch builds the
        // required grant from the sandbox NAME (not its id), so fetch the
        // backend-assigned name (`<name_hint>-<id[..8]>`) and scope to it.
        let summary = sandbox_get(&mut d, &created.sandbox_id).await?;
        let exec_grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![summary.name.clone()],
        };
        let exec_cap = issue_capability(&mut d, &encode_grant(&exec_grant), "live-exec").await?;

        // Exec a REAL dynamic binary that reads the workspace file and compares
        // the credential's EXACT value (via sha256, never echoing the secret).
        let script = format!(
            "cat /workspace/data.txt && test \"$(printf %s \"${SECRET_ENV}\" | sha256sum | cut -d' ' -f1)\" = \"{secret_hash}\""
        );
        let cmd = sbx::ExecCommandProto {
            argv: vec!["/bin/sh".into(), "-c".into(), script],
            env: vec![],
            cwd: String::new(),
            stdin: vec![],
            has_stdin: false,
            capture_stdout: true,
            capture_stderr: true,
            wall_time_ms: 15_000,
        };
        let report = sandbox_exec_when_ready(&mut d, &created.sandbox_id, &cmd, &exec_cap).await?;
        assert!(
            report.has_exit_code,
            "exec produced no exit code: {report:?}"
        );
        let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
        assert_eq!(
            report.exit_code, 0,
            "exec should succeed (exact secret + workspace read); stderr: {stderr}"
        );
        assert_eq!(
            &report.stdout[..],
            &file_bytes[..],
            "stdout should be the workspace file bytes"
        );

        // Prove the Bun donor stage landed in the rootfs (commit 8b13f12):
        // `bun` runs in-guest. Invoked by absolute path — /usr/local/bin is
        // NOT on a bare exec's default PATH (only recipe launches set it).
        // Readiness is already established above, so a plain `sandbox_exec`
        // suffices; a SEPARATE exec keeps the exact-stdout assertion intact.
        // (Validated on the x86_64 devbox alongside the Linux rootfs SHA
        // recapture.)
        let bun = sandbox_exec(
            &mut d,
            &created.sandbox_id,
            &recipe_sh("/usr/local/bin/bun --version", 15_000),
            &exec_cap,
        )
        .await?;
        assert!(
            bun.has_exit_code,
            "bun --version produced no exit code: {bun:?}"
        );
        let bun_stderr = String::from_utf8_lossy(&bun.stderr).into_owned();
        assert_eq!(
            bun.exit_code, 0,
            "`bun --version` should run in-guest (Bun donor stage); stderr: {bun_stderr}"
        );
        let bun_version = String::from_utf8_lossy(&bun.stdout).trim().to_string();
        assert!(
            !bun_version.is_empty(),
            "`bun --version` printed nothing; stderr: {bun_stderr}"
        );
        eprintln!("live_happy_path: in-guest bun {bun_version}");

        // Destroy.
        sandbox_destroy(&mut d, &created.sandbox_id, &lifecycle_cap).await?;
    }

    // ---- Shutdown + audit / cleanup asserts -----------------------------
    let state_dir = d.state_dir.path().to_path_buf();
    let (store, audit) = d.shutdown_and_open_audit().await?;

    let chain = audit.verify_chain(false).await.context("verify chain")?;
    assert!(
        chain.valid,
        "chain invalid at {:?}",
        chain.first_invalid_sequence
    );

    let entries = audit.query(AuditQuery::default()).await?;
    // handle.used with calling_sandbox == sandbox_id (resolved at handshake).
    let handle_used = entries
        .iter()
        .filter(|e| e.event_kind == "handle.used")
        .filter_map(|e| audit_proto::HandleUsedPayload::decode(&e.payload[..]).ok())
        .find(|p| p.calling_sandbox == sandbox_id);
    assert!(
        handle_used.is_some(),
        "expected a handle.used audit with calling_sandbox == {sandbox_id}; kinds present: {:?}",
        entries
            .iter()
            .map(|e| e.event_kind.as_str())
            .collect::<Vec<_>>()
    );
    // The lifecycle chain is present.
    let kinds: std::collections::HashSet<&str> =
        entries.iter().map(|e| e.event_kind.as_str()).collect();
    for k in [
        "sandbox.created",
        "sandbox.exec_started",
        "sandbox.exec_completed",
        "sandbox.destroyed",
    ] {
        assert!(
            kinds.contains(k),
            "missing audit kind {k}; present: {kinds:?}"
        );
    }

    // Cleanup: control DIR removed (the per-sandbox <id>/ holding daemon.sock).
    let control_dir = state_dir.join("sandbox-sockets").join(&sandbox_id);
    assert!(
        !control_dir.exists(),
        "per-sandbox control dir not cleaned: {}",
        control_dir.display()
    );

    store.close().await;
    Ok(())
}

// =============================================================================
// Linux-only fixtures: the static-musl `seccomp-probe` + kernel checks.
// =============================================================================

/// Every way a probe test gives up without running the probe (kernel
/// features, the probe build, a failed create, a kernel too old for the
/// right under test) exits through here: a greppable deferral, and a hard
/// failure where `PROXENOS_REQUIRE_SECCOMP_PROBE` is set (CI's Linux job).
/// Mirrors `native_linux.rs::defer_probe`, which carries the why.
fn defer_probe(why: &str) {
    assert!(
        std::env::var_os("PROXENOS_REQUIRE_SECCOMP_PROBE").is_none(),
        "PROXENOS_REQUIRE_SECCOMP_PROBE is set, but a probe test did not run the probe: {why}"
    );
    eprintln!("DEFERRED[seccomp-probe-not-run]: {why}");
}

/// Build the static-pie musl `seccomp-probe` fixture; `None` through
/// [`defer_probe`] if the musl target / build is unavailable. Mirrors
/// `native_linux.rs::build_probe`.
fn build_probe() -> Option<PathBuf> {
    let mut here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    while !here.join("Cargo.lock").exists() {
        if !here.pop() {
            defer_probe("build_probe: no workspace root above CARGO_MANIFEST_DIR");
            return None;
        }
    }
    let manifest = here.join("crates/proxenos-sandbox/tests/fixtures/seccomp-probe/Cargo.toml");
    if !manifest.exists() {
        defer_probe(&format!(
            "build_probe: manifest not found at {}",
            manifest.display()
        ));
        return None;
    }
    let status = match std::process::Command::new("cargo")
        .args([
            "build",
            "--target",
            "x86_64-unknown-linux-musl",
            "--release",
            "--manifest-path",
        ])
        .arg(&manifest)
        .status()
    {
        Ok(status) => status,
        Err(e) => {
            defer_probe(&format!("build_probe: could not run cargo: {e}"));
            return None;
        }
    };
    if !status.success() {
        defer_probe(&format!("build_probe: cargo build failed: {status}"));
        return None;
    }
    let probe = here.join(
        "crates/proxenos-sandbox/tests/fixtures/seccomp-probe/\
         target/x86_64-unknown-linux-musl/release/seccomp-probe",
    );
    if !probe.exists() {
        defer_probe(&format!(
            "build_probe: artifact not found at {}",
            probe.display()
        ));
        return None;
    }
    Some(probe)
}

/// A read-only bind of the probe binary at `/host/seccomp-probe`.
fn probe_mount(probe: &Path) -> sbx::MountProto {
    bind_mount(probe, "/host/seccomp-probe", true)
}

/// An `ExecCommandProto` invoking the probe with `subcommand`.
fn probe_cmd(subcommand: &str) -> sbx::ExecCommandProto {
    sbx::ExecCommandProto {
        argv: vec!["/host/seccomp-probe".into(), subcommand.into()],
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 30_000,
    }
}

/// Parse `<major>.<minor>` from `/proc/sys/kernel/osrelease` ≥ floor.
fn kernel_at_least(want_major: u32, want_minor: u32) -> bool {
    let Ok(rel) = std::fs::read_to_string("/proc/sys/kernel/osrelease") else {
        return false;
    };
    let mut parts = rel.trim().split('.');
    let major = parts.next().and_then(|s| s.parse::<u32>().ok());
    let minor = parts.next().map(|s| {
        s.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u32>()
            .unwrap_or(0)
    });
    matches!((major, minor), (Some(a), Some(b)) if (a, b) >= (want_major, want_minor))
}

// =============================================================================
// clone3 / glibc-fork probe (seccomp `clone3` -> EPERM fallback watch-item)
// =============================================================================

/// Deliberate probe for the `clone3` seccomp watch-item. Proxenos's seccomp
/// profile denies `clone3` with the profile default `EPERM` (not `ENOSYS`)
/// and allows the legacy `clone`. glibc's `fork`/`posix_spawn` fall back to
/// `clone` only on `ENOSYS`, NOT on `EPERM` — so a dynamically-linked
/// (Debian-trixie glibc) process that forks its own subprocess could fail
/// to spawn if its libc reaches for `clone3` first. The musl entrypoint
/// (which uses `clone`) and a single non-forking `exec` like `echo` never
/// surface this; it only appears when the spawned command ITSELF forks a
/// grandchild. This runs exactly that path — a glibc shell pipeline
/// (`sh -c 'ls / | wc -l'`, two real glibc binaries plus the shell's fork
/// for the pipe) — and asserts it runs cleanly. A non-zero exit / spawn
/// error here means the trixie glibc reaches for `clone3` and the profile
/// must give `clone3` its own `ENOSYS` rule (see the seccomp profile).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_glibc_fork_pipeline_clone3() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_glibc_fork_pipeline_clone3: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount()],
        vec![],
        minimal_limits(),
        "live-fork",
        "live_glibc_fork_pipeline_clone3",
    )
    .await?
    else {
        return Ok(());
    };

    let cmd = sbx::ExecCommandProto {
        argv: vec!["/bin/sh".into(), "-c".into(), "ls / | wc -l".into()],
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 15_000,
    };
    let report = sandbox_exec_when_ready(&mut d, &sandbox_id, &cmd, &exec_cap).await?;
    let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
    let stdout = String::from_utf8_lossy(&report.stdout).into_owned();
    assert_eq!(
        report.exit_code, 0,
        "glibc fork pipeline failed (clone3 watch-item: seccomp denies clone3 \
         with EPERM and glibc may not fall back to clone) — stderr: {stderr}"
    );
    // `wc -l` over a non-empty `/` is a positive integer; proves both the
    // fork(s) and the two exec'd glibc binaries ran.
    let count: u32 = stdout.trim().parse().unwrap_or(0);
    assert!(
        count > 0,
        "expected a positive line count from `ls / | wc -l`, got stdout {stdout:?}"
    );

    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;
    Ok(())
}

// =============================================================================
// Test B — flagship security boundaries through the daemon (AC5, AC6)
// =============================================================================

/// landlock-escape + seccomp-deny, exact-errno via the probe, driven through
/// `SandboxExec`. The probe exits 0 only when it observed the EXPECTED denial
/// (`EROFS` or `EACCES` for a rootfs write — the read-only rootfs mount,
/// then landlock beneath it; `EPERM` for seccomp). A clean audit trail (exec_completed, no
/// internal failure) satisfies the PRD's "fails gracefully" requirement.
///
/// Also asserts the PERMITTED side of the landlock partition: writing
/// `/dev/null` (`O_WRONLY|O_TRUNC`) SUCCEEDS — the regression guard for the
/// `DEFAULT_WRITABLE_DEVICES` grant. Without it the RO `/` rule blocks the
/// write and ordinary tools (git, anything redirecting to `/dev/null`) break.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_landlock_and_seccomp_deny() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        defer_probe(&format!("live_landlock_and_seccomp_deny: {reason}"));
        return Ok(());
    }
    let Some(probe) = build_probe() else {
        return Ok(());
    };

    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount(), probe_mount(&probe)],
        vec![],
        minimal_limits(),
        "live-sec",
        "live_landlock_and_seccomp_deny",
    )
    .await?
    else {
        defer_probe(
            "live_landlock_and_seccomp_deny: SandboxCreate failed (the reason is logged above)",
        );
        return Ok(());
    };

    // rootfs-escape: write /etc/passwd -> EROFS/EACCES (probe exits 0).
    let report =
        sandbox_exec_when_ready(&mut d, &sandbox_id, &probe_cmd("etc-write"), &exec_cap).await?;
    let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
    assert_eq!(
        report.exit_code, 0,
        "the /etc/passwd write must be denied (EROFS or EACCES); probe stderr: {stderr}"
    );
    // On kernel >= 6.2, truncate too (EROFS from the mount, else landlock's EACCES).
    if kernel_at_least(6, 2) {
        let r = sandbox_exec(&mut d, &sandbox_id, &probe_cmd("etc-truncate"), &exec_cap).await?;
        assert_eq!(
            r.exit_code,
            0,
            "truncate must be denied (EROFS or EACCES) on kernel >= 6.2; stderr: {}",
            String::from_utf8_lossy(&r.stderr)
        );
    } else {
        defer_probe("live_landlock_and_seccomp_deny: kernel < 6.2, etc-truncate not checked");
    }
    // landlock-escape beneath the read-only mount: a create on the writable
    // /dev tmpfs -> EACCES, which only landlock gives (probe exits 0).
    let r = sandbox_exec(&mut d, &sandbox_id, &probe_cmd("dev-create"), &exec_cap).await?;
    assert_eq!(
        r.exit_code,
        0,
        "landlock should deny a create under /dev with EACCES; stderr: {}",
        String::from_utf8_lossy(&r.stderr)
    );
    // landlock beneath the read-only mount, on a file the sandbox owns on the
    // writable /proc: a write-open, and on kernel >= 6.2 a truncate -> EACCES.
    let r = sandbox_exec(&mut d, &sandbox_id, &probe_cmd("proc-write"), &exec_cap).await?;
    assert_eq!(
        r.exit_code,
        0,
        "landlock should deny a /proc write-open with EACCES; stderr: {}",
        String::from_utf8_lossy(&r.stderr)
    );
    if kernel_at_least(6, 2) {
        let r = sandbox_exec(&mut d, &sandbox_id, &probe_cmd("proc-truncate"), &exec_cap).await?;
        assert_eq!(
            r.exit_code,
            0,
            "landlock should deny a /proc truncate with EACCES on kernel >= 6.2; stderr: {}",
            String::from_utf8_lossy(&r.stderr)
        );
    } else {
        defer_probe("live_landlock_and_seccomp_deny: kernel < 6.2, proc-truncate not checked");
    }
    // seccomp-deny: keyctl -> EPERM (probe exits 0).
    let r = sandbox_exec(&mut d, &sandbox_id, &probe_cmd("keyctl"), &exec_cap).await?;
    assert_eq!(
        r.exit_code,
        0,
        "seccomp should deny keyctl with EPERM; stderr: {}",
        String::from_utf8_lossy(&r.stderr)
    );

    // landlock-PERMIT: writing /dev/null must SUCCEED (`> /dev/null` opens it
    // O_WRONLY|O_TRUNC). Regression guard for the DEFAULT_WRITABLE_DEVICES
    // grant — without it the RO `/` rule EACCES's the write and git can't run.
    let devnull = sandbox_exec(&mut d, &sandbox_id, &sh_check(": > /dev/null"), &exec_cap).await?;
    assert_eq!(
        devnull.exit_code,
        0,
        "writing /dev/null must succeed under rootless landlock; stderr: {}",
        String::from_utf8_lossy(&devnull.stderr)
    );

    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;

    // Clean audit trail: the boundary execs completed (no internal failure).
    let (store, audit) = d.shutdown_and_open_audit().await?;
    let entries = audit.query(AuditQuery::default()).await?;
    let kinds: std::collections::HashSet<&str> =
        entries.iter().map(|e| e.event_kind.as_str()).collect();
    assert!(
        kinds.contains("sandbox.exec_completed"),
        "expected sandbox.exec_completed in the audit trail: {kinds:?}"
    );
    assert!(
        !kinds.contains("sandbox.exec_failed"),
        "boundary execs should complete cleanly, not fail internally: {kinds:?}"
    );
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    store.close().await;
    Ok(())
}

/// cgroup-OOM (AC5): a 64 MiB sandbox; `memhog` allocates until the cgroup
/// OOM-killer fires. The exec report must show the child did NOT exit cleanly
/// (killed / non-zero) — the live, daemon-tier proof that the memory limit
/// enforces. (Sandbox-level `MemoryLimitExceeded` classification is a backend
/// concern; here only the exec child OOMs, not the long-lived init.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_cgroup_oom() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        defer_probe(&format!("live_cgroup_oom: {reason}"));
        return Ok(());
    }
    let Some(probe) = build_probe() else {
        return Ok(());
    };
    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let mut limits = minimal_limits();
    limits.memory_bytes = 64 * 1024 * 1024;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount(), probe_mount(&probe)],
        vec![],
        limits,
        "live-oom",
        "live_cgroup_oom",
    )
    .await?
    else {
        defer_probe("live_cgroup_oom: SandboxCreate failed (the reason is logged above)");
        return Ok(());
    };

    let report =
        sandbox_exec_when_ready(&mut d, &sandbox_id, &probe_cmd("memhog"), &exec_cap).await?;
    let clean_exit = report.has_exit_code && report.exit_code == 0;
    assert!(
        !clean_exit,
        "memhog should be OOM-killed before exiting cleanly; report: {report:?}"
    );
    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;
    Ok(())
}

/// wall-clock (AC5): a 3s-wall-time sandbox terminates with
/// `WallClockExceeded`. Exercises the supervisor's wall-clock -> SIGTERM
/// (entrypoint-handled) -> zombie-aware grace -> finalize path live.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_wall_clock_terminates() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_wall_clock_terminates: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let mut limits = minimal_limits();
    limits.wall_time_ms = 3_000;
    let Some((sandbox_id, _exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount()],
        vec![],
        limits,
        "live-wall",
        "live_wall_clock_terminates",
    )
    .await?
    else {
        return Ok(());
    };

    // Poll for wall-clock termination rather than a fixed 7s sleep: return as soon
    // as the supervisor terminates the sandbox (a few seconds past its 3s wall-time
    // limit). A generous bound still FAILS with a clear message if termination
    // never fires — a broken wall-clock arm must surface as a failure, never a hang
    // or a silent pass.
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let summary = loop {
        let s = sandbox_get(&mut d, &sandbox_id).await?;
        if !s.terminated_at.is_empty() {
            break s;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "sandbox not terminated within 20s of its 3s wall-clock limit \
             (wall-clock termination appears broken); last summary: {s:?}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    assert_eq!(
        summary.termination_reason, "wall_clock_exceeded",
        "expected wall_clock_exceeded; got {:?}",
        summary.termination_reason
    );
    Ok(())
}

// =============================================================================
// Test C — live multi-user isolation (ownership opacity against a real
// container). A second live IPC identity isn't obtainable from one test
// process (auth is SO_PEERCRED uid -> user), so we reassign a live sandbox's
// owner to a side-channel-seeded user B and assert A can no longer see it.
// =============================================================================

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_multi_user_isolation() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_multi_user_isolation: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, _exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount()],
        vec![],
        minimal_limits(),
        "live-iso",
        "live_multi_user_isolation",
    )
    .await?
    else {
        return Ok(());
    };

    // Sanity: A (the owner) sees its own live sandbox.
    let summary = sandbox_get(&mut d, &sandbox_id).await?;
    assert_eq!(summary.id, sandbox_id);

    // Side-channel: seed user B and reassign the live sandbox's owner to B.
    {
        let pool = open_side_pool(d.state_dir.path()).await?;
        let user_b = seed_user_b(&pool).await?;
        reassign_owner(&pool, &sandbox_id, &user_b).await?;
        pool.close().await;
    }

    // A can no longer see B's sandbox: get -> not_found, list excludes it.
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SandboxGet(proto::SandboxGetRequest {
            sandbox_id: sandbox_id.clone(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::Error(e) => {
            assert_eq!(e.code, "not_found", "A must not see B's sandbox; got {e:?}")
        }
        other => return Err(anyhow!("expected not_found, got {other:?}")),
    }
    let lid = d.req_id();
    let list_body = round_trip(
        &mut d.conn,
        lid,
        proto::client_frame::Body::SandboxList(proto::SandboxListRequest {
            include_terminated: true,
        }),
    )
    .await?;
    let listed = expect_ok(list_body, |b| match b {
        proto::server_frame::Body::SandboxList(r) => Some(r),
        _ => None,
    })?;
    assert!(
        !listed.sandboxes.iter().any(|s| s.id == sandbox_id),
        "A's list leaked B's sandbox"
    );

    // Cleanup: reassign back to A and destroy (avoid leaking the container).
    let owner_a = summary.owner_user.clone();
    {
        let pool = open_side_pool(d.state_dir.path()).await?;
        reassign_owner(&pool, &sandbox_id, &owner_a).await?;
        pool.close().await;
    }
    sandbox_destroy(&mut d, &sandbox_id, &lifecycle).await?;
    Ok(())
}

// =============================================================================
// Test D — live daemon-restart orphan reconciliation (AC9)
// =============================================================================

/// AC9, daemon-restart path: after a hard `proxd` SIGKILL, the restarted
/// daemon's `reconcile_at_startup` reaps the orphaned sandbox BEFORE binding
/// its IPC listener — marking the row Orphaned, wiping the per-sandbox control
/// dir, and auditing `sandbox.orphan_reconciled`. This proves the full restart
/// path live, through the daemon and across a real `proxd` process boundary.
///
/// Reason classification: in the LIVE path the surviving container's entrypoint
/// self-terminates on control-channel loss (`linux.rs` returns `Ok(())` ->
/// `exit(0)` when the daemon connection drops — intentional hygiene, no zombie
/// containers), so by reconcile time the init is gone and the reason is
/// `pid_dead`. The alive-survivor branches (`daemon_restart` cgroup-scoped
/// SIGKILL, `backend_unreachable`) are unit-tested at the backend tier with a
/// synthetic alive pid (`native_linux.rs`); we accept any valid reconcile
/// reason here and assert the reconcile EFFECT.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_daemon_restart_reconciles_orphan() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_daemon_restart_reconciles_orphan: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount()],
        vec![],
        minimal_limits(),
        "live-orphan",
        "live_daemon_restart_reconciles_orphan",
    )
    .await?
    else {
        return Ok(());
    };

    // Ensure the container is fully up (handshake complete) so the restart sees
    // a live survivor whose libcontainer state loads (reason: daemon_restart).
    let ready = sbx::ExecCommandProto {
        argv: vec!["/bin/echo".into(), "ready".into()],
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 15_000,
    };
    let report = sandbox_exec_when_ready(&mut d, &sandbox_id, &ready, &exec_cap).await?;
    assert_eq!(report.exit_code, 0, "pre-restart readiness exec failed");

    // Read the container init pid (host pid ns) via the side channel so we can
    // confirm the cgroup-scoped reconcile kill actually reaped it.
    let init_pid: i64 = {
        let pool = open_side_pool(d.state_dir.path()).await?;
        let row: (Option<String>,) =
            sqlx::query_as("SELECT backend_handle FROM sandboxes WHERE id = ?")
                .bind(&sandbox_id)
                .fetch_one(&pool)
                .await
                .context("read backend_handle")?;
        pool.close().await;
        row.0
            .context("backend_handle is null")?
            .parse()
            .context("backend_handle is not a pid")?
    };
    let control_dir = d.state_dir.path().join("sandbox-sockets").join(&sandbox_id);
    assert!(
        control_dir.exists(),
        "control dir should exist before restart"
    );
    assert!(
        Path::new(&format!("/proc/{init_pid}")).exists(),
        "container init pid {init_pid} should be alive before restart"
    );

    // Hard restart: SIGKILL proxd (the container survives) -> a fresh proxd
    // reconciles the survivor at startup.
    d.restart().await?;

    // The survivor is reconciled. (New daemon -> fresh session; same OS uid
    // resolves to the same owner, so Get on the orphaned sandbox is allowed.)
    open_session(&mut d).await?;
    let summary = sandbox_get(&mut d, &sandbox_id).await?;
    assert!(
        !summary.terminated_at.is_empty(),
        "reconciled sandbox should be terminated: {summary:?}"
    );
    assert_eq!(
        summary.termination_reason, "orphaned",
        "expected termination_reason 'orphaned'; got {:?}",
        summary.termination_reason
    );
    assert!(
        !control_dir.exists(),
        "reconcile should wipe the per-sandbox control dir: {}",
        control_dir.display()
    );
    // The container init is gone (it self-exited on control-channel loss; for
    // an alive survivor reconcile's cgroup-scoped SIGKILL would reap it).
    assert!(
        wait_pid_gone(init_pid, Duration::from_secs(5)).await,
        "container init pid {init_pid} should be gone after reconcile"
    );

    // Audit: sandbox.orphan_reconciled for this sandbox, any valid reason.
    let (store, audit) = d.shutdown_and_open_audit().await?;
    let entries = audit.query(AuditQuery::default()).await?;
    let reconciled = entries
        .iter()
        .filter(|e| e.event_kind == "sandbox.orphan_reconciled")
        .filter_map(|e| audit_proto::SandboxOrphanReconciledPayload::decode(&e.payload[..]).ok())
        .find(|p| p.sandbox_id == sandbox_id)
        .expect("expected a sandbox.orphan_reconciled audit for the survivor");
    assert!(
        matches!(
            reconciled.reason.as_str(),
            "pid_dead" | "daemon_restart" | "backend_unreachable"
        ),
        "reconcile reason should be a valid orphan reason; got {:?}",
        reconciled.reason
    );
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    store.close().await;
    Ok(())
}

// =============================================================================
// Test H — v1.0/3.4–3.7: DnsAllowList egress, BOTH paths proven live.
//
// Proves youki-0010 resolved: a `DnsAllowList` sandbox CREATES (the shared
// egress socket rides in via the hard-linked control directory, not a
// socket-file bind, which youki 0.6.0 refused), `lo` comes up in the sandbox
// netns, the in-guest relay reaches the daemon egress proxy, and the proxy enforces
// policy. Two tests drive a real `curl` through `HTTPS_PROXY` and assert the
// audit log:
//   * `..._denies`: an OUT-of-policy destination -> `destination_not_in_policy`
//     (the policy gate rejects on the CONNECT host:port, before any DNS).
//   * `..._allows` (v1.0/3.7): an IN-policy destination -> the per-connection
//     capability re-check PASSES (create now registers the threaded
//     `NetworkPolicy` capability, not the `SandboxLifecycle` grant), the proxy
//     splices the tunnel, and `network.connection_allowed` (authorized by the
//     issued cap) + `network.connection_closed` (bytes crossed) land.
// =============================================================================

/// A `curl` exec that routes through the in-guest egress relay. `HTTPS_PROXY`
/// is set explicitly on the exec env (don't rely on the init's inherited
/// proxy env); curl then issues `CONNECT <host>:<port>` to the relay
/// (`127.0.0.2:3128`), which the daemon proxy parses + policy-checks.
///
/// `-k` (insecure): the guest image ships `curl` without a CA bundle (and the
/// allow-path echo upstream isn't a real TLS server anyway), so `-k` skips CA
/// loading and lets curl reach the handshake and push its ClientHello through
/// the tunnel. The allow-path proof is the bytes crossing + the `network.*`
/// audits, never a completed HTTPS request or curl's exit code.
fn curl_via_proxy(url: &str) -> sbx::ExecCommandProto {
    sbx::ExecCommandProto {
        argv: vec![
            "/usr/bin/curl".into(),
            "-sS".into(),
            "-k".into(),
            // Override the spec-injected NO_PROXY (v1.0/7.4): this fixture
            // deliberately proxies a loopback URL (the allowed destination
            // is a HOST-side echo server the daemon dials), which production
            // guests never do — real loopback targets bypass the relay.
            "--noproxy".into(),
            String::new(),
            "--max-time".into(),
            "10".into(),
            url.into(),
        ],
        env: vec![sbx::EnvEntryProto {
            name: "HTTPS_PROXY".into(),
            value: Some(sbx::EnvValueProto {
                value: Some(sbx::env_value_proto::Value::Literal(
                    "http://127.0.0.2:3128".into(),
                )),
            }),
        }],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 20_000,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_dns_allow_list_egress_denies() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_dns_allow_list_egress_denies: {reason}");
        return Ok(());
    }

    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let open = open_session(&mut d).await?;
    assert_eq!(open.bindings[0].role_id, "owner");

    let sandbox_id;
    {
        let caps = list_capabilities(&mut d, "session").await?;
        let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;

        // Policy: allow `example.com:443` (HTTPS) only. v1.0/3.7: a
        // DnsAllowList sandbox now REQUIRES a matching `NetworkPolicy`
        // capability — the create-time gate enforces `requested ⊆ grant` —
        // so mint one from the same policy the spec embeds.
        let (policy, policy_proto) = https_policy("example.com", 443);
        let np_cap = issue_network_policy(&mut d, policy, "live-egress-deny-np").await?;

        // A DnsAllowList sandbox REQUIRES the daemon-socket mount: the egress
        // socket surfaces via the same `/run/proxenos` directory bind (it is
        // hard-linked into the per-sandbox control dir at create).
        let spec = sbx::SandboxSpecProto {
            kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNative as i32,
            limits: Some(minimal_limits()),
            mounts: vec![daemon_socket_mount()],
            env: vec![],
            networking: sbx::NetworkingModeProto::NetworkingModeDnsAllowList as i32,
            wasm_module_id: String::new(),
            wasi_features: None,
            label: "live-e2e egress deny".into(),
            recipe_content_hash: String::new(),
            recipe_id: String::new(),
            name_hint: "live-egress".into(),
            policy: Some(policy_proto),
        }
        .encode_to_vec();

        let created = match sandbox_create(&mut d, &spec, &lifecycle_cap, &np_cap).await {
            Ok(c) => c,
            Err(e) => {
                defer_live_sandbox(
                    "live_dns_allow_list_egress_denies",
                    &format!(
                        "SandboxCreate failed (proxd likely built without an embedded base \
                         image, or no cgroups/systemd here): {e}"
                    ),
                );
                return Ok(());
            }
        };
        sandbox_id = created.sandbox_id.clone();
        assert_eq!(created.kind, "native_linux");

        let summary = sandbox_get(&mut d, &created.sandbox_id).await?;
        let exec_grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![summary.name.clone()],
        };
        let exec_cap =
            issue_capability(&mut d, &encode_grant(&exec_grant), "live-egress-exec").await?;

        // OUT-of-policy destination -> denied at the policy gate. `.invalid`
        // never resolves, but the proxy denies on the CONNECT host:port string
        // BEFORE any DNS, so the result is deterministic. (The IN-policy ALLOW
        // path is proven live by `live_dns_allow_list_egress_allows`.)
        let out = sandbox_exec_when_ready(
            &mut d,
            &created.sandbox_id,
            &curl_via_proxy("https://blocked.invalid/"),
            &exec_cap,
        )
        .await?;
        eprintln!(
            "out-of-policy curl: exit={} stderr={}",
            out.exit_code,
            String::from_utf8_lossy(&out.stderr)
        );

        sandbox_destroy(&mut d, &created.sandbox_id, &lifecycle_cap).await?;
    }

    // ---- Shutdown + audit asserts -------------------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );

    // All `network.connection_denied` reasons attributed to this sandbox.
    let reasons: Vec<String> = audit
        .query(AuditQuery::default())
        .await?
        .into_iter()
        .filter(|e| e.event_kind == "network.connection_denied")
        .filter(|e| e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone()))
        .filter_map(|e| audit_proto::NetworkConnectionDeniedPayload::decode(&e.payload[..]).ok())
        .map(|p| p.denial_reason)
        .collect();

    assert!(
        reasons.iter().any(|r| r == "destination_not_in_policy"),
        "expected a network.connection_denied/destination_not_in_policy for the \
         out-of-policy CONNECT (proves the egress socket is connectable in-guest \
         and the policy gate denies); reasons seen: {reasons:?}"
    );

    // v1.0/3.8: the denial is also mirrored into network_connections — a
    // terminal `denied` row (no close) carrying the policy reason.
    let conn_rows = network_connection_rows(store.pool(), &sandbox_id).await?;
    assert!(
        conn_rows.iter().any(|(decision, reason, _up, closed)| {
            decision == "denied"
                && reason.as_deref() == Some("destination_not_in_policy")
                && !*closed
        }),
        "expected a denied network_connections row (destination_not_in_policy, no close); \
         rows: {conn_rows:?}"
    );

    store.close().await;
    Ok(())
}

/// v1.0/3.7: the egress ALLOW path, live. A `DnsAllowList` sandbox holding a
/// real `NetworkPolicy` capability reaches an in-policy destination — the
/// per-connection capability re-check passes, the proxy opens the tunnel, and
/// bytes flow. The destination is a host-side echo server: the daemon proxy
/// `connect`s to it host-side (the sandbox's empty netns cannot), so the test
/// is deterministic and needs no internet. curl's TLS handshake against the
/// non-TLS echo fails — we assert the AUDITS, not curl's exit:
/// `network.connection_allowed` (authorized by the issued np cap) and
/// `network.connection_closed` with bytes that crossed the tunnel. That allow
/// audit is unreachable under the pre-3.7 fail-closed code.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_dns_allow_list_egress_allows() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_dns_allow_list_egress_allows: {reason}");
        return Ok(());
    }

    // Host-side echo server: the in-policy destination the proxy connects to.
    // future/0158: the egress proxy refuses a loopback upstream, so the
    // echo listens on this host's own non-loopback address and the policy
    // opts in to private addresses.
    let Some(lan) = primary_dialable_ipv4() else {
        require_live_sandbox(
            "live_dns_allow_list_egress_allows",
            "this host has no non-loopback IPv4 the egress proxy would dial (none, or link-local or 0/8 only)",
        );
        eprintln!(
            "skipping live_dns_allow_list_egress_allows: this host has no non-loopback IPv4 the egress proxy would dial (none, or link-local or 0/8 only)"
        );
        return Ok(());
    };
    let echo_port = spawn_echo_server(lan).await;

    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let open = open_session(&mut d).await?;
    assert_eq!(open.bindings[0].role_id, "owner");

    let sandbox_id;
    let np_cap;
    {
        let caps = list_capabilities(&mut d, "session").await?;
        let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;

        // Policy + matching capability: allow only the echo server
        // (<lan>:<echo_port>, HTTPS/CONNECT).
        let (policy, policy_proto) = lan_https_policy(&lan.to_string(), echo_port);
        np_cap = issue_network_policy(&mut d, policy, "live-egress-allow-np").await?;

        let spec = sbx::SandboxSpecProto {
            kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNative as i32,
            limits: Some(minimal_limits()),
            mounts: vec![daemon_socket_mount()],
            env: vec![],
            networking: sbx::NetworkingModeProto::NetworkingModeDnsAllowList as i32,
            wasm_module_id: String::new(),
            wasi_features: None,
            label: "live-e2e egress allow".into(),
            recipe_content_hash: String::new(),
            recipe_id: String::new(),
            name_hint: "live-egress-allow".into(),
            policy: Some(policy_proto),
        }
        .encode_to_vec();

        let created = match sandbox_create(&mut d, &spec, &lifecycle_cap, &np_cap).await {
            Ok(c) => c,
            Err(e) => {
                defer_live_sandbox(
                    "live_dns_allow_list_egress_allows",
                    &format!(
                        "SandboxCreate failed (proxd likely built without an embedded base \
                         image, or no cgroups/systemd here): {e}"
                    ),
                );
                return Ok(());
            }
        };
        sandbox_id = created.sandbox_id.clone();
        assert_eq!(created.kind, "native_linux");

        let summary = sandbox_get(&mut d, &created.sandbox_id).await?;
        let exec_grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![summary.name.clone()],
        };
        let exec_cap =
            issue_capability(&mut d, &encode_grant(&exec_grant), "live-egress-allow-exec").await?;

        // In-policy CONNECT to the echo server. curl's TLS handshake fails
        // against a non-TLS echo (non-zero exit, ignored) — the point is that
        // the tunnel OPENS and bytes cross it.
        let inn = sandbox_exec_when_ready(
            &mut d,
            &created.sandbox_id,
            &curl_via_proxy(&format!("https://{lan}:{echo_port}/")),
            &exec_cap,
        )
        .await?;
        eprintln!(
            "in-policy curl: exit={} stderr={}",
            inn.exit_code,
            String::from_utf8_lossy(&inn.stderr)
        );

        sandbox_destroy(&mut d, &created.sandbox_id, &lifecycle_cap).await?;
    }

    // ---- Shutdown + audit asserts -------------------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    let entries = audit.query(AuditQuery::default()).await?;
    let for_sandbox = |kind: &str| -> Vec<Vec<u8>> {
        entries
            .iter()
            .filter(|e| e.event_kind == kind)
            .filter(|e| {
                e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone())
            })
            .map(|e| e.payload.clone())
            .collect()
    };

    // The load-bearing proof: a `network.connection_allowed` authorized by the
    // issued NetworkPolicy capability (NOT the SandboxLifecycle pass). This is
    // unreachable under the pre-3.7 fail-closed registration.
    let allowed_caps: Vec<String> = for_sandbox("network.connection_allowed")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionAllowedPayload::decode(&p[..]).ok())
        .map(|p| p.policy_capability_id)
        .collect();
    assert!(
        allowed_caps.contains(&np_cap),
        "expected network.connection_allowed authorized by the issued NetworkPolicy cap \
         {np_cap}; allow audits named: {allowed_caps:?}"
    );

    // Bytes crossed the tunnel (curl's TLS ClientHello), proving a live splice.
    let uploaded: u64 = for_sandbox("network.connection_closed")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionClosedPayload::decode(&p[..]).ok())
        .map(|p| p.bytes_uploaded)
        .sum();
    assert!(
        uploaded > 0,
        "expected bytes to cross the egress tunnel; got 0 uploaded"
    );

    // The fail-closed reason must NOT appear for this sandbox (the 3.7 flip).
    let disagreed = for_sandbox("network.connection_denied")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionDeniedPayload::decode(&p[..]).ok())
        .any(|p| p.denial_reason == "policy_disagrees_with_capability");
    assert!(
        !disagreed,
        "in-policy CONNECT must not be denied with policy_disagrees_with_capability (3.7 flip)"
    );

    // v1.0/3.8: the same connection is mirrored into the queryable
    // `network_connections` table — an `allowed` row stamped closed with
    // bytes. Proves the real sandbox's egress reached the table, not just
    // the audit log.
    let conn_rows = network_connection_rows(store.pool(), &sandbox_id).await?;
    assert!(
        conn_rows
            .iter()
            .any(|(decision, _reason, up, closed)| decision == "allowed" && *up > 0 && *closed),
        "expected an allowed+closed network_connections row with bytes; rows: {conn_rows:?}"
    );

    store.close().await;
    Ok(())
}

/// v1.0/3.8 (the deferred manual gate): the egress allow path against the REAL
/// internet with REAL TLS verification. A `DnsAllowList` sandbox holding a
/// `NetworkPolicy` capability for `github.com` shallow-clones a tiny public repo
/// over HTTPS through the egress proxy. Unlike the echo-server allow test, this
/// asserts the clone actually SUCCEEDS (`exit 0` + the repo's `README` present)
/// — which only holds if the guest's CA bundle validates github's certificate
/// end-to-end through the spliced tunnel. Opt-in: needs outbound internet, so it
/// self-skips unless `PROXENOS_LIVE_INTERNET_TESTS` is set (CI / offline devboxes
/// stay green). Run on the x86_64 devbox:
///   PROXENOS_LIVE_INTERNET_TESTS=1 cargo test -p proxenos-daemon \
///     --test integration live_real_internet -- --nocapture
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_real_internet_git_clone_allows() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping live_real_internet_git_clone_allows: {reason}");
        return Ok(());
    }
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_real_internet_git_clone_allows: {reason}");
        return Ok(());
    }

    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let open = open_session(&mut d).await?;
    assert_eq!(open.bindings[0].role_id, "owner");

    let sandbox_id;
    let np_cap;
    {
        let caps = list_capabilities(&mut d, "session").await?;
        let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;

        // Allow github.com (apex + subdomains), 443/HTTPS — mint the cap from
        // the SAME policy the spec embeds so the create-time `requested ⊆ grant`
        // gate passes.
        let (policy, policy_proto) = github_clone_policy();
        np_cap = issue_network_policy(&mut d, policy, "live-git-clone-np").await?;

        // DnsAllowList REQUIRES the daemon-socket mount (the egress socket
        // surfaces via the same `/run/proxenos` bind); a tmpfs at `/tmp` gives
        // git a writable clone destination (the rootfs is read-only).
        let spec = sbx::SandboxSpecProto {
            kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNative as i32,
            limits: Some(minimal_limits()),
            mounts: vec![daemon_socket_mount(), tmpfs_mount("/tmp", 64 * 1024 * 1024)],
            env: vec![],
            networking: sbx::NetworkingModeProto::NetworkingModeDnsAllowList as i32,
            wasm_module_id: String::new(),
            wasi_features: None,
            label: "live-e2e real-internet git clone allow".into(),
            recipe_content_hash: String::new(),
            recipe_id: String::new(),
            name_hint: "live-git-clone".into(),
            policy: Some(policy_proto),
        }
        .encode_to_vec();

        let created = match sandbox_create(&mut d, &spec, &lifecycle_cap, &np_cap).await {
            Ok(c) => c,
            Err(e) => {
                defer_live_sandbox(
                    "live_real_internet_git_clone_allows",
                    &format!(
                        "SandboxCreate failed (proxd likely built without an embedded base \
                         image, or no cgroups/systemd here): {e}"
                    ),
                );
                return Ok(());
            }
        };
        sandbox_id = created.sandbox_id.clone();
        assert_eq!(created.kind, "native_linux");

        let summary = sandbox_get(&mut d, &created.sandbox_id).await?;
        let exec_grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![summary.name.clone()],
        };
        let exec_cap =
            issue_capability(&mut d, &encode_grant(&exec_grant), "live-git-clone-exec").await?;

        // The real clone over verified HTTPS. exit 0 is the proof that the CA
        // bundle validated github's cert through the spliced tunnel.
        let clone = sandbox_exec_when_ready(
            &mut d,
            &created.sandbox_id,
            &git_clone_cmd(HELLO_WORLD_REPO, "/tmp/hello"),
            &exec_cap,
        )
        .await?;
        eprintln!(
            "git clone: exit={} stderr={}",
            clone.exit_code,
            String::from_utf8_lossy(&clone.stderr)
        );
        assert_eq!(
            clone.exit_code,
            0,
            "git clone of {HELLO_WORLD_REPO} should succeed over verified HTTPS; stderr: {}",
            String::from_utf8_lossy(&clone.stderr)
        );

        // The clone really materialized content (not just an empty exit 0).
        let checked = sandbox_exec(
            &mut d,
            &created.sandbox_id,
            &sh_check("test -f /tmp/hello/README"),
            &exec_cap,
        )
        .await?;
        assert_eq!(
            checked.exit_code,
            0,
            "cloned repo should contain README; stderr: {}",
            String::from_utf8_lossy(&checked.stderr)
        );

        sandbox_destroy(&mut d, &created.sandbox_id, &lifecycle_cap).await?;
    }

    // ---- Shutdown + audit asserts -------------------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    let entries = audit.query(AuditQuery::default()).await?;
    let for_sandbox = |kind: &str| -> Vec<Vec<u8>> {
        entries
            .iter()
            .filter(|e| e.event_kind == kind)
            .filter(|e| {
                e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone())
            })
            .map(|e| e.payload.clone())
            .collect()
    };

    // A `network.connection_allowed` authorized by the issued NetworkPolicy cap.
    let allowed_caps: Vec<String> = for_sandbox("network.connection_allowed")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionAllowedPayload::decode(&p[..]).ok())
        .map(|p| p.policy_capability_id)
        .collect();
    assert!(
        allowed_caps.contains(&np_cap),
        "expected network.connection_allowed authorized by the issued NetworkPolicy cap \
         {np_cap}; allow audits named: {allowed_caps:?}"
    );

    // Bytes crossed the tunnel (git's smart-HTTP request bodies).
    let uploaded: u64 = for_sandbox("network.connection_closed")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionClosedPayload::decode(&p[..]).ok())
        .map(|p| p.bytes_uploaded)
        .sum();
    assert!(
        uploaded > 0,
        "expected bytes to cross the egress tunnel; got 0 uploaded"
    );

    // The same egress is mirrored into the queryable `network_connections` table.
    let conn_rows = network_connection_rows(store.pool(), &sandbox_id).await?;
    assert!(
        conn_rows
            .iter()
            .any(|(decision, _reason, up, closed)| decision == "allowed" && *up > 0 && *closed),
        "expected an allowed+closed network_connections row with bytes; rows: {conn_rows:?}"
    );

    store.close().await;
    Ok(())
}

/// v1.0/3.8 (the deferred manual gate): the egress deny path against a real,
/// resolvable, OUT-of-policy host. The policy allows only `github.com`; a clone
/// of `gitlab.com` is 403'd by the proxy on the CONNECT host:port string before
/// any connection leaves the host, so git exits non-zero and the denial is
/// audited + mirrored. Opt-in (`PROXENOS_LIVE_INTERNET_TESTS`); pairs with the
/// allow test above.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_real_internet_git_clone_denies() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping live_real_internet_git_clone_denies: {reason}");
        return Ok(());
    }
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_real_internet_git_clone_denies: {reason}");
        return Ok(());
    }

    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let open = open_session(&mut d).await?;
    assert_eq!(open.bindings[0].role_id, "owner");

    let sandbox_id;
    {
        let caps = list_capabilities(&mut d, "session").await?;
        let lifecycle_cap = find_cap(&caps, "sandbox_lifecycle")?;

        // Policy allows github.com only; the gitlab clone below is out of policy.
        let (policy, policy_proto) = github_clone_policy();
        let np_cap = issue_network_policy(&mut d, policy, "live-git-deny-np").await?;

        let spec = sbx::SandboxSpecProto {
            kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNative as i32,
            limits: Some(minimal_limits()),
            mounts: vec![daemon_socket_mount(), tmpfs_mount("/tmp", 64 * 1024 * 1024)],
            env: vec![],
            networking: sbx::NetworkingModeProto::NetworkingModeDnsAllowList as i32,
            wasm_module_id: String::new(),
            wasi_features: None,
            label: "live-e2e real-internet git clone deny".into(),
            recipe_content_hash: String::new(),
            recipe_id: String::new(),
            name_hint: "live-git-deny".into(),
            policy: Some(policy_proto),
        }
        .encode_to_vec();

        let created = match sandbox_create(&mut d, &spec, &lifecycle_cap, &np_cap).await {
            Ok(c) => c,
            Err(e) => {
                defer_live_sandbox(
                    "live_real_internet_git_clone_denies",
                    &format!(
                        "SandboxCreate failed (proxd likely built without an embedded base \
                         image, or no cgroups/systemd here): {e}"
                    ),
                );
                return Ok(());
            }
        };
        sandbox_id = created.sandbox_id.clone();
        assert_eq!(created.kind, "native_linux");

        let summary = sandbox_get(&mut d, &created.sandbox_id).await?;
        let exec_grant = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![summary.name.clone()],
        };
        let exec_cap =
            issue_capability(&mut d, &encode_grant(&exec_grant), "live-git-deny-exec").await?;

        // Out-of-policy clone -> the proxy 403s the CONNECT, so git fails.
        let clone = sandbox_exec_when_ready(
            &mut d,
            &created.sandbox_id,
            &git_clone_cmd(GITLAB_OUT_OF_POLICY_REPO, "/tmp/blocked"),
            &exec_cap,
        )
        .await?;
        eprintln!(
            "out-of-policy git clone: exit={} stderr={}",
            clone.exit_code,
            String::from_utf8_lossy(&clone.stderr)
        );
        assert_ne!(
            clone.exit_code,
            0,
            "git clone of an out-of-policy host must fail (proxy 403); stderr: {}",
            String::from_utf8_lossy(&clone.stderr)
        );

        sandbox_destroy(&mut d, &created.sandbox_id, &lifecycle_cap).await?;
    }

    // ---- Shutdown + audit asserts -------------------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );

    let reasons: Vec<String> = audit
        .query(AuditQuery::default())
        .await?
        .into_iter()
        .filter(|e| e.event_kind == "network.connection_denied")
        .filter(|e| e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone()))
        .filter_map(|e| audit_proto::NetworkConnectionDeniedPayload::decode(&e.payload[..]).ok())
        .map(|p| p.denial_reason)
        .collect();
    assert!(
        reasons.iter().any(|r| r == "destination_not_in_policy"),
        "expected a network.connection_denied/destination_not_in_policy for the \
         out-of-policy gitlab clone; reasons seen: {reasons:?}"
    );

    let conn_rows = network_connection_rows(store.pool(), &sandbox_id).await?;
    assert!(
        conn_rows.iter().any(|(decision, reason, _up, closed)| {
            decision == "denied"
                && reason.as_deref() == Some("destination_not_in_policy")
                && !*closed
        }),
        "expected a denied network_connections row (destination_not_in_policy, no close); \
         rows: {conn_rows:?}"
    );

    store.close().await;
    Ok(())
}

// =============================================================================
// Test H — byzantion/9.2: the writable-bind live roundtrip. All prior live
// coverage binds RO-only (e.g. live_spec_with_credential); this proves the
// rw claim in BOTH directions (guest-touch → host-observe AND host-touch →
// guest-observe) and decodes the 9.1 sandbox.created mount record — the
// suite's first SandboxCreatedPayload decode.
// =============================================================================

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_sandbox_writable_bind_roundtrip() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_sandbox_writable_bind_roundtrip: {reason}");
        return Ok(());
    }

    // Host workspace seeded with a file (the host-touch direction).
    let workspace = TempDir::new()?;
    let seed_bytes = b"proxenos-9-2-host-seed\n";
    std::fs::write(workspace.path().join("host-seed.txt"), seed_bytes)?;

    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let lifecycle_cap = open_owner_lifecycle(&mut d).await?;
    let sandbox_id;
    {
        let Some((id, exec_cap)) = create_live(
            &mut d,
            &lifecycle_cap,
            vec![
                daemon_socket_mount(),
                bind_mount(workspace.path(), "/workspace", /* readonly= */ false),
            ],
            vec![],
            minimal_limits(),
            "live-rw-bind",
            "live_sandbox_writable_bind_roundtrip",
        )
        .await?
        else {
            return Ok(());
        };
        sandbox_id = id;

        // host-touch → guest-observe: the seeded file reads back in-guest.
        let report = sandbox_exec_when_ready(
            &mut d,
            &sandbox_id,
            &recipe_sh("cat /workspace/host-seed.txt", 15_000),
            &exec_cap,
        )
        .await?;
        let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
        assert!(
            report.has_exit_code && report.exit_code == 0,
            "in-guest read of the host-seeded file failed; stderr: {stderr}"
        );
        assert_eq!(
            &report.stdout[..],
            &seed_bytes[..],
            "stdout should be the host-seeded bytes"
        );

        // guest-touch → host-observe: write in-guest, read it host-side.
        let report = sandbox_exec(
            &mut d,
            &sandbox_id,
            &recipe_sh(
                "printf proxenos-9-2-from-guest > /workspace/from-guest.txt",
                15_000,
            ),
            &exec_cap,
        )
        .await?;
        let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
        assert!(
            report.has_exit_code && report.exit_code == 0,
            "in-guest write into the rw bind failed; stderr: {stderr}"
        );
        let host_read = std::fs::read(workspace.path().join("from-guest.txt"))
            .context("the guest-written file must appear host-side")?;
        assert_eq!(&host_read[..], b"proxenos-9-2-from-guest");

        sandbox_destroy(&mut d, &sandbox_id, &lifecycle_cap).await?;
    }

    // ---- Shutdown + the 9.1 mount record --------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    let created = audit
        .query(AuditQuery {
            event_kind: Some("sandbox.created".into()),
            ..Default::default()
        })
        .await?
        .into_iter()
        .filter_map(|e| audit_proto::SandboxCreatedPayload::decode(&e.payload[..]).ok())
        .find(|p| p.sandbox_id == sandbox_id)
        .expect("a sandbox.created payload for the rw-bind sandbox");
    // Backend truth: exactly the rw bind, realized "bind"; the DaemonSocket
    // channel is never recorded as a mount; backend records carry no role.
    assert_eq!(
        created.mounts.len(),
        1,
        "exactly the bind record (channels are not mounts): {:?}",
        created.mounts
    );
    let m = &created.mounts[0];
    assert_eq!(m.guest_path, "/workspace");
    // The path without links: the scratch folder may lie behind one of the system.
    let resolved = std::fs::canonicalize(workspace.path()).unwrap();
    assert_eq!(m.host_path, resolved.to_string_lossy());
    assert!(m.read_write, "the record must say read_write");
    assert_eq!(m.realization, "bind");
    assert!(m.role.is_empty(), "backend records carry no role");
    store.close().await;
    Ok(())
}

/// A folder shared with a micro-VM through a link of the system's, and one behind
/// a link of the user's own, on a real daemon. The create core's own tests use a
/// stand-in for the backend; here its look and the Firecracker share meet.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_fc_shares_a_folder_through_a_system_link_and_refuses_a_users_link() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "live_fc_shares_a_folder_through_a_system_link_and_refuses_a_users_link";

    // `/var/run` is root's link to `/run`; the user's own folder lies below it.
    let uid = rustix::process::getuid();
    let through_the_link = PathBuf::from(format!("/var/run/user/{}", uid.as_raw()));
    if uid.is_root() || std::fs::read_link("/var/run").is_err() || !through_the_link.is_dir() {
        defer_firecracker_tier(
            test_name,
            "it needs /var/run to be a link, and /var/run/user/<uid> of a user who is not root",
        );
        return Ok(());
    }
    let base = TempDir::new_in(&through_the_link)?;
    let resolved = std::fs::canonicalize(base.path())?;
    assert_ne!(base.path(), resolved, "INSTRUMENT: no link on the path");
    for name in ["shared", "real/sub"] {
        std::fs::create_dir_all(resolved.join(name))?;
    }
    std::fs::write(resolved.join("shared/from-host"), "host")?;
    std::os::unix::fs::symlink("real", resolved.join("link"))?;

    let mut d = LiveDaemon::spawn().await?;
    let lifecycle_cap = open_owner_lifecycle(&mut d).await?;
    let drive = drive_fc_share_by_links(&mut d, &lifecycle_cap, base.path(), &resolved);
    let drive = drive.await;
    // A VMM can outlive a killed daemon, so a failure ends its micro-VM first.
    if drive.is_err() {
        destroy_live_vms(&mut d).await;
    }
    let sandbox_id = match drive? {
        Ok(id) => id,
        Err(unavailable) => {
            defer_firecracker_tier(test_name, &unavailable);
            return Ok(());
        }
    };

    // The record names the folder by its path without links.
    let (store, audit) = d.shutdown_and_open_audit().await?;
    let created = audit
        .query(AuditQuery {
            event_kind: Some("sandbox.created".into()),
            ..Default::default()
        })
        .await?
        .into_iter()
        .filter_map(|e| audit_proto::SandboxCreatedPayload::decode(&e.payload[..]).ok())
        .find(|p| p.sandbox_id == sandbox_id)
        .context("a sandbox.created payload for the micro-VM")?;
    let recorded: Vec<&str> = created.mounts.iter().map(|m| &*m.host_path).collect();
    assert_eq!(recorded, [resolved.join("shared").to_string_lossy()]);
    store.close().await;
    Ok(())
}

/// The part of the test above that needs the daemon: the share `given`/shared, then
/// the refusal below `resolved`/link. The micro-VM's id, or, inside, why this host
/// has no Firecracker tier.
async fn drive_fc_share_by_links(
    d: &mut LiveDaemon,
    lifecycle_cap: &str,
    given: &Path,
    resolved: &Path,
) -> Result<std::result::Result<String, String>> {
    let spec = |host: &Path| {
        sbx::SandboxSpecProto {
            kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32,
            limits: Some(minimal_limits()),
            mounts: vec![
                daemon_socket_mount(),
                bind_mount(host, "/workspace", /* readonly= */ false),
            ],
            networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
            label: "live-e2e links".into(),
            name_hint: "live-fc-links".into(),
            ..Default::default()
        }
        .encode_to_vec()
    };

    let created = match sandbox_create(d, &spec(&given.join("shared")), lifecycle_cap, "").await {
        Ok(created) => created,
        Err(e)
            if e.to_string()
                .starts_with("SandboxCreate error unavailable:") =>
        {
            return Ok(Err(e.to_string()));
        }
        Err(e) => return Err(e),
    };
    let summary = sandbox_get(d, &created.sandbox_id).await?;
    anyhow::ensure!(summary.kind == "native_linux_vm", "{summary:?}");
    let exec_grant = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec![summary.name],
    };
    let exec_cap = issue_capability(d, &encode_grant(&exec_grant), "live-exec").await?;
    // Both directions. The backend's open follows no link, not even the system's, so
    // there is a share at all only because the daemon handed over the resolved path.
    let report = sandbox_exec_when_ready(
        d,
        &created.sandbox_id,
        &recipe_sh(
            "cat /workspace/from-host && printf guest > /workspace/from-guest",
            15_000,
        ),
        &exec_cap,
    )
    .await?;
    anyhow::ensure!(
        report.has_exit_code && report.exit_code == 0 && report.stdout == b"host",
        "the guest reads and writes the shared folder: {report:?}"
    );
    let written = std::fs::read(resolved.join("shared/from-guest"))
        .context("the file that the guest wrote")?;
    anyhow::ensure!(written == b"guest", "{written:?}");

    // The user's link stands above the folder. The daemon's own look refuses it: the
    // backend's refusal, which would come later, begins with "invalid sandbox spec".
    let rows = sandbox_rows(d).await?;
    let link = resolved.join("link");
    let behind = link.join("sub");
    let refusal = match sandbox_create(d, &spec(&behind), lifecycle_cap, "").await {
        Ok(vm) => anyhow::bail!("a share behind the user's link made {}", vm.sandbox_id),
        Err(e) => e.to_string(),
    };
    let expected = format!(
        "SandboxCreate error bad_request: cannot share \"{}\" with the sandbox: \"{}\" in it is \
         a link to \"{}\". Proxenos does not follow this link. If you made the link, share the \
         folder or file it points to. If you did not, check what put it there.",
        behind.display(),
        link.display(),
        resolved.join("real").display()
    );
    anyhow::ensure!(refusal == expected, "{refusal}\nnot\n{expected}");
    let after = sandbox_rows(d).await?;
    anyhow::ensure!(
        after == rows,
        "the refusal left a row: {rows}, then {after}"
    );

    sandbox_destroy(d, &created.sandbox_id, lifecycle_cap).await?;
    Ok(Ok(created.sandbox_id))
}

/// How many rows the daemon's `sandboxes` table has.
async fn sandbox_rows(d: &LiveDaemon) -> Result<i64> {
    let pool = open_side_pool(d.state_dir.path()).await?;
    let (rows,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sandboxes")
        .fetch_one(&pool)
        .await?;
    pool.close().await;
    Ok(rows)
}

/// owed/release-readiness/t13/03 end to end on a real daemon: the shipped
/// CLI's sync exec (`sleep 120`, no wall time) is killed mid-run, and its
/// session closes within seconds (`common::assert_killed_cli_closes_its_session`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_killed_cli_closes_its_session() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = kernel_skip_reason() {
        eprintln!("skipping live_killed_cli_closes_its_session: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn_with_container_opt_in(86_400).await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount()],
        vec![],
        minimal_limits(),
        "live-dead-cli",
        "live_killed_cli_closes_its_session",
    )
    .await?
    else {
        return Ok(());
    };
    // The control channel is up before the CLI's exec (a VM boots first).
    sandbox_exec_when_ready(&mut d, &sandbox_id, &sh_check("true"), &exec_cap).await?;
    assert_killed_cli_closes_its_session(&mut d, &sandbox_id, "CONTAINER").await
}
