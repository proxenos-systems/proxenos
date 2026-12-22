// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The Windows Service Control Manager integration (v1.0/phase-12 M12.5b slice D):
//! run the privileged helper as a Windows service + the install/uninstall tooling.
//!
//! ## Why a service (not the slice-B elevated console)
//!
//! Slice B's [`crate::run_helper`] runs in an elevated console until Ctrl-C — fine
//! for dev, but the privileged helper must outlive any interactive session and
//! start before the per-user daemon logs in. The Windows-native realization is an
//! auto-start **service**: the SCM launches it under a privileged account at boot,
//! and it serves the scoped helper pipe for the life of the machine. This is the
//! Windows analog of macOS's launchd/`launchd.rs` and Linux's
//! systemd-user/`systemd.rs` daemon-lifecycle helpers (app-side, shelling
//! `launchctl`/`systemctl`); here the lifecycle is daemon-side because the service
//! IS the privileged process.
//!
//! ## Why the `windows-service` crate (not raw FFI)
//!
//! The SCM dance — `StartServiceCtrlDispatcher` / `RegisterServiceCtrlHandlerEx` /
//! `SetServiceStatus`, and `Create/Open/Delete/ControlService` for install — is all
//! `unsafe` Win32. `proxenos-hcs-helper` is NOT one of the allowed-`unsafe`
//! crates (only `proxenos-ipc`/`-sandbox`/`-agent-entrypoint`/`-hcs`/`-avf` are), so we use
//! the `windows-service` crate (0.8), which encapsulates that `unsafe` behind a safe
//! API. The HCS calls themselves stay in `proxenos-hcs`; this module adds no FFI.
//!
//! ## Where `allow_sid` / `pipe` come from at service start (the load-bearing choice)
//!
//! A Windows service has two argument sources, and only one is reliable:
//!
//! - The `Vec<OsString>` the SCM hands to `ServiceMain` — the service *start
//!   arguments*. These are empty unless someone passes args to `StartService`, so
//!   they are NOT a dependable config channel (the macro hands them to
//!   `service_main`, which ignores them).
//! - The service's **ImagePath** command line — the registry value `create_service`
//!   writes. The SCM launches the binary with exactly that command line, so it
//!   reaches the process via `std::env::args()` like any other invocation. This is
//!   reliable and account-independent.
//!
//! So [`install_service`] bakes `run-service --allow-sid <sid> [--pipe <p>]` into
//! the ImagePath; the binary's `main()` parses it with clap (the `RunService`
//! subcommand) and passes the values to [`run_as_service`], which stashes them in a
//! `OnceLock` for the generated `service_main` to read before the dispatcher
//! blocks.
//!
//! We deliberately do NOT key this off a `proxenos_store::default_state_dir()`
//! config file. `default_state_dir()` resolves a PER-PROFILE path
//! (`%LOCALAPPDATA%\proxenos`), and a service running as `LocalSystem` has the
//! *system* profile, not the per-user daemon's — so a config the installer wrote
//! under its own profile would be invisible to the service. ImagePath args sidestep
//! the profile mismatch entirely and need no extra file or crate.

use std::ffi::OsString;
use std::fs::File;
use std::os::windows::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::Context;
use tokio_util::sync::CancellationToken;
use windows_service::define_windows_service;
use windows_service::service::{
    ServiceAccess, ServiceControl, ServiceControlAccept, ServiceErrorControl, ServiceExitCode,
    ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{
    self, ServiceControlHandlerResult, ServiceStatusHandle,
};
use windows_service::service_dispatcher;
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

/// The SCM service key name (used for register/install/open/delete) — the project
/// crate name, so it reads clearly in `services.msc` and `sc query`.
pub const SERVICE_NAME: &str = "proxenos-hcs-helper";

/// The friendly display name shown in `services.msc`.
pub const SERVICE_DISPLAY_NAME: &str = "Proxenos HCS-lifecycle helper";

/// The helper's folder under Program Files, and its exe's name there.
const INSTALL_FOLDER: &str = "Proxenos";
const INSTALLED_EXE: &str = "proxenos-hcs-helper.exe";

/// The per-user daemon's logon scheduled-task name (see [`install_daemon_task`]).
const DAEMON_TASK_NAME: &str = "Proxenos Daemon";

/// All Proxenos services/tasks run a single process type.
const SERVICE_TYPE: ServiceType = ServiceType::OWN_PROCESS;

/// The runtime config [`service_main`] needs, captured by `main()` from the
/// reliable ImagePath args (NOT the SCM start-args) before the dispatcher blocks.
struct ServiceConfig {
    pipe: OsString,
    allow_sid: String,
}

/// Set once by [`run_as_service`] before `service_dispatcher::start`, read by the
/// generated [`service_main`] (which runs on an SCM-spawned thread and so can't be
/// handed parameters directly).
static SERVICE_CONFIG: OnceLock<ServiceConfig> = OnceLock::new();

define_windows_service!(ffi_service_main, service_main);

/// Enter the SCM dispatcher: connect this process to the Service Control Manager
/// and block in `service_main` until the service is stopped. Invoked by the
/// `run-service` subcommand, which the installed service's ImagePath carries — so
/// `pipe`/`allow_sid` come from the ImagePath args `main()` already parsed (see the
/// module docs on why ImagePath, not a state-dir config, is the source of truth).
pub fn run_as_service(pipe: OsString, allow_sid: String) -> anyhow::Result<()> {
    SERVICE_CONFIG
        .set(ServiceConfig { pipe, allow_sid })
        .map_err(|_| anyhow::anyhow!("service config already set"))?;
    // Blocks for the life of the service; the SCM calls `ffi_service_main` (→
    // `service_main`) on a fresh thread once we're connected.
    service_dispatcher::start(SERVICE_NAME, ffi_service_main)
        .context("connect to the Windows service control manager (StartServiceCtrlDispatcher)")
}

/// The service entry point the `define_windows_service!` macro routes to. Runs on
/// an SCM-spawned thread; the SCM *start arguments* are unreliable (see module
/// docs), so we ignore them and read the ImagePath-derived config from the
/// `OnceLock`. Errors are logged — there is nowhere to propagate to from here.
fn service_main(_scm_start_args: Vec<OsString>) {
    if let Err(e) = run_service() {
        tracing::error!(error = format!("{e:#}"), "helper service exited with error");
    }
}

/// Report a single SCM status transition. Wraps the one `ServiceStatus` builder so
/// each transition site stays a one-liner; the `windows_service::Error` is mapped
/// to `anyhow` with context.
fn report(
    handle: &ServiceStatusHandle,
    state: ServiceState,
    controls: ServiceControlAccept,
    exit_code: ServiceExitCode,
    wait_hint: Duration,
) -> anyhow::Result<()> {
    handle
        .set_service_status(ServiceStatus {
            service_type: SERVICE_TYPE,
            current_state: state,
            controls_accepted: controls,
            exit_code,
            // We report each pending state exactly once, so a static checkpoint of
            // 0 is correct (checkpoints only need to advance across *repeated*
            // reports of the same pending state to signal progress).
            checkpoint: 0,
            wait_hint,
            process_id: None,
        })
        .context("report service status to the SCM (SetServiceStatus)")
}

/// The synchronous service body: register the control handler, drive the
/// StartPending → Running → StopPending → Stopped status machine, and run the
/// existing async [`crate::run_helper`] accept loop on a tokio runtime built here
/// (the SCM ServiceMain thread is sync). The control handler cancels a
/// [`CancellationToken`] on Stop/Shutdown, which [`crate::run_helper`] selects on
/// to break its accept loop — so the run-loop itself is reused verbatim, no
/// duplicated accept logic.
fn run_service() -> anyhow::Result<()> {
    let config = SERVICE_CONFIG
        .get()
        .ok_or_else(|| anyhow::anyhow!("service config not set before dispatch"))?;

    let shutdown = CancellationToken::new();

    // The SCM invokes this handler on its own thread for each control event.
    // Stop and Shutdown both mean "wind down": cancel the token. Interrogate is a
    // status-only ack; everything else is unimplemented.
    let handler_token = shutdown.clone();
    let event_handler = move |control_event| -> ServiceControlHandlerResult {
        match control_event {
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            ServiceControl::Stop | ServiceControl::Shutdown => {
                handler_token.cancel();
                ServiceControlHandlerResult::NoError
            }
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    };
    let status_handle = service_control_handler::register(SERVICE_NAME, event_handler)
        .context("register the SCM control handler (RegisterServiceCtrlHandlerEx)")?;

    // StartPending while we build the runtime; a generous wait_hint guards against
    // the SCM declaring us hung on a slow host (we reach Running synchronously and
    // quickly right after).
    report(
        &status_handle,
        ServiceState::StartPending,
        ServiceControlAccept::empty(),
        ServiceExitCode::Win32(0),
        Duration::from_secs(30),
    )?;

    // run_helper is async (a tokio accept loop); the ServiceMain thread is sync, so
    // build a runtime here and block on it — multi-thread to match the console
    // entrypoint's `#[tokio::main]`.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("build the tokio runtime for the service")?;

    // Running: from here we accept Stop + machine Shutdown. (The pipe bind happens
    // inside run_helper below; a bind failure surfaces as an immediate
    // Running → Stopped(nonzero) transition, which is the correct SCM signal.)
    report(
        &status_handle,
        ServiceState::Running,
        ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
        ServiceExitCode::Win32(0),
        Duration::default(),
    )?;
    tracing::info!(service = SERVICE_NAME, "helper service running");

    let result = runtime.block_on(crate::run_helper(
        config.pipe.clone(),
        &config.allow_sid,
        shutdown,
    ));

    // StopPending → Stopped on the way out, reporting the exit code so the SCM can
    // surface a failed run.
    report(
        &status_handle,
        ServiceState::StopPending,
        ServiceControlAccept::empty(),
        ServiceExitCode::Win32(0),
        Duration::from_secs(5),
    )?;
    let exit_code = match &result {
        Ok(()) => ServiceExitCode::Win32(0),
        Err(e) => {
            tracing::error!(error = format!("{e:#}"), "helper run loop failed");
            // A service-specific nonzero code; the SCM only needs it to be nonzero
            // to mark the stop as a failure.
            ServiceExitCode::ServiceSpecific(1)
        }
    };
    report(
        &status_handle,
        ServiceState::Stopped,
        ServiceControlAccept::empty(),
        exit_code,
        Duration::default(),
    )?;

    result
}

/// Translate the `--account` CLI value to the `ServiceInfo::account_name` the Win32
/// API expects: `LocalSystem` is represented by `None` (the SCM default account);
/// anything else is passed through verbatim as a named service account (e.g.
/// `"NT AUTHORITY\\LocalService"`), which the SCM resolves at create time.
fn resolve_account(account: &str) -> Option<OsString> {
    match account {
        "LocalSystem" | "localsystem" | "SYSTEM" | "" => None,
        other => Some(OsString::from(other)),
    }
}

/// Put a copy of the helper exe `source` in `folder` and return the copy's path.
///
/// Folder and copy are both made new, so their access lists are what the
/// folder above hands down, never those of the source, an older copy or an
/// older folder. No permission is read. For that, `source` may not be the
/// installed copy itself, which would keep the list it has.
fn place_helper(source: &Path, folder: &Path) -> anyhow::Result<PathBuf> {
    let installed = folder.join(INSTALLED_EXE);
    if installed.exists() && installed.canonicalize()? == source.canonicalize()? {
        anyhow::bail!(
            "{} is the installed copy. Run install-service from the new build, in another folder.",
            installed.display()
        );
    }
    // Before anything is deleted.
    let mut from = File::open(source).with_context(|| format!("open {}", source.display()))?;
    clear_install_folder(folder)?;
    // Fails if one is there again.
    std::fs::create_dir(folder).with_context(|| format!("create {}", folder.display()))?;
    let mut copy = || -> std::io::Result<()> {
        let mut to = File::create_new(&installed)?;
        std::io::copy(&mut from, &mut to)?;
        to.sync_all()
    };
    copy().with_context(|| format!("copy {} to {}", source.display(), installed.display()))?;
    Ok(installed)
}

/// Remove an older install `folder`, which may hold the helper's exe and
/// nothing else; that is judged before anything is deleted. A link in its
/// place is removed as a link, and what it leads to is left alone. While a
/// helper runs from the older exe Windows refuses to delete it, and so does
/// this. Anything that is not a folder is left for `create_dir` to refuse.
fn clear_install_folder(folder: &Path) -> anyhow::Result<()> {
    let kind = match std::fs::symlink_metadata(folder) {
        Ok(found) => found.file_type(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("look at {}", folder.display())),
    };
    if kind.is_dir() {
        for entry in
            std::fs::read_dir(folder).with_context(|| format!("list {}", folder.display()))?
        {
            let entry = entry.with_context(|| format!("list {}", folder.display()))?;
            if !entry.file_name().eq_ignore_ascii_case(INSTALLED_EXE) {
                anyhow::bail!(
                    "{} holds {} besides the helper. Move it out, then run install-service again.",
                    folder.display(),
                    entry.file_name().display()
                );
            }
        }
        // One call, because it follows no link: the folder may be one a user
        // can change, who could put a link in its place after the look above
        // (std documents the call as safe against that on Windows). A file
        // added since the look goes with the folder.
        std::fs::remove_dir_all(folder).with_context(|| {
            format!(
                "remove the older {} (if the helper service is running, run uninstall-service first)",
                folder.display()
            )
        })
    } else if kind.is_symlink_dir() {
        std::fs::remove_dir(folder).with_context(|| format!("remove the link {}", folder.display()))
    } else {
        Ok(())
    }
}

/// Copy `source` into `folder` and describe the service that runs the copy.
/// Without a copy there is no description, so nothing can be registered.
fn prepare_service(
    name: &str,
    source: &Path,
    folder: &Path,
    allow_sid: &str,
    account: &str,
    pipe: Option<&str>,
) -> anyhow::Result<ServiceInfo> {
    let mut launch_arguments = vec![
        OsString::from("run-service"),
        OsString::from("--allow-sid"),
        OsString::from(allow_sid),
    ];
    if let Some(p) = pipe {
        launch_arguments.push(OsString::from("--pipe"));
        launch_arguments.push(OsString::from(p));
    }
    Ok(ServiceInfo {
        name: OsString::from(name),
        display_name: OsString::from(SERVICE_DISPLAY_NAME),
        service_type: SERVICE_TYPE,
        // Auto-start: the privileged helper must be up before the per-user daemon
        // logs in and tries to delegate a VM-lifecycle call.
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: place_helper(source, folder)?,
        launch_arguments,
        dependencies: vec![],
        account_name: resolve_account(account),
        account_password: None,
    })
}

/// Install the helper as an auto-start Windows service (requires elevation — the
/// SCM `CREATE_SERVICE` right). This exe is first copied to
/// `Program Files\Proxenos`, and the service runs that copy: the service starts
/// as LocalSystem, and by default nobody but an administrator can change a file
/// there or rename a folder above it (owed release-readiness/t9/20). The
/// ImagePath is `<the copy> run-service --allow-sid <sid> [--pipe <p>]`, so the
/// service starts the dispatcher and reads its config from those (reliable)
/// ImagePath args.
///
/// **Not covered:** this exe, its folder and the folders above it. Nothing checks
/// them. The copy is read from this exe's path, not from the running image, and
/// this elevated process can load DLLs, and an `sc.exe`
/// (`ensure_vmcompute_autostart`), from its own folder. So a user who can change
/// any of these before or during the install can still decide what LocalSystem
/// runs.
///
/// `account` defaults to `LocalSystem` at the CLI layer. **Privilege floor:** the
/// helper only needs the HCS VM-lifecycle rights, which `LocalSystem` has; the
/// narrower target is the `Hyper-V Administrators` group (`S-1-5-32-578`). That is
/// a *group*, not a runnable service account, so narrowing isn't a one-liner — it
/// means a dedicated service account (or a virtual account) ADDED to that group,
/// and whether the HvSocket/HCS rights survive that drop has to be measured on a
/// real Windows host. Until that empirical M12.5 result lands, `LocalSystem` is the
/// known-working floor and `--account` exists to test alternatives. A service
/// under any other account is NOT a supported posture: its pipe is owned by that
/// account, which the daemon's `Connection::connect_pipe` refuses unless it is
/// the daemon's own account (a same-account service is admitted, as a same-user
/// console helper is; LocalSystem or the caller's own SID only — gortyn/phase-8
/// review W1), so the future
/// Hyper-V-Administrators narrowing must revisit `connect_pipe`'s admitted set.
pub fn install_service(allow_sid: &str, account: &str, pipe: Option<&str>) -> anyhow::Result<()> {
    let folder = proxenos_hcs::program_files_dir()
        .context("find the Program Files folder")?
        .join(INSTALL_FOLDER);
    let installed = install_service_in(SERVICE_NAME, &folder, allow_sid, account, pipe)?;

    ensure_vmcompute_autostart();

    tracing::info!(
        service = SERVICE_NAME,
        account,
        exe = %installed.display(),
        "installed helper service (auto-start); it runs the copy named here"
    );
    Ok(())
}

/// [`install_service`] under a chosen service name and folder, so the elevated
/// test never touches the installed service. Returns the copy's path.
fn install_service_in(
    name: &str,
    folder: &Path,
    allow_sid: &str,
    account: &str,
    pipe: Option<&str>,
) -> anyhow::Result<PathBuf> {
    // Opened first: without elevation this fails before anything is copied.
    let manager_access = ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE;
    let manager = ServiceManager::local_computer(None::<&str>, manager_access)
        .context("open the service control manager (requires elevation)")?;

    let source = std::env::current_exe().context("resolve the helper's own exe path")?;
    let service_info = prepare_service(name, &source, folder, allow_sid, account, pipe)?;

    let service = manager
        .create_service(&service_info, ServiceAccess::CHANGE_CONFIG)
        .context("create the helper service")?;
    service
        .set_description(
            "Proxenos privileged HCS VM-lifecycle helper: creates/starts/stops the \
             Linux UVMs the per-user Proxenos daemon delegates over a scoped named pipe.",
        )
        .context("set the helper service description")?;
    Ok(service_info.executable_path)
}

/// Make the Host Compute Service (`vmcompute`) auto-start. It ships
/// `StartType=Manual`, so after a reboot it is stopped until something
/// demand-starts it — and proxd's guest-image unpack grants the `S-1-5-83-0`
/// (`NT VIRTUAL MACHINE\Virtual Machines`) SID read access on the kernel/initrd, a
/// SID that only *resolves* while vmcompute runs. A stopped HCS therefore aborts
/// proxd boot (the `icacls` grant fails with `ERROR_NONE_MAPPED`) before any helper
/// call. Setting `vmcompute` to auto-start makes the tier survive reboots without a
/// manual `Start-Service`. Best-effort and elevated (`install_service` already
/// holds SCM rights, and the doctor shells `sc` likewise): the helper install still
/// succeeds if this can't be applied — the operator can run
/// `sc config vmcompute start= auto`, and `proxenos-doctor virtualization` reports a
/// stopped HCS.
fn ensure_vmcompute_autostart() {
    match std::process::Command::new("sc")
        .args(["config", "vmcompute", "start=", "auto"])
        .output()
    {
        Ok(out) if out.status.success() => {
            tracing::info!("set vmcompute (Host Compute Service) to auto-start");
        }
        Ok(out) => {
            tracing::warn!(
                code = out.status.code(),
                detail = %String::from_utf8_lossy(&out.stdout).trim_end(),
                "could not set vmcompute to auto-start; run `sc config vmcompute start= auto` \
                 manually so the HCS tier survives a reboot"
            );
        }
        Err(e) => {
            tracing::warn!(error = %e, "could not invoke sc.exe to set vmcompute auto-start");
        }
    }
}

/// Stop (best-effort) + delete the helper Windows service (requires elevation).
/// Idempotent enough for an operator: a missing service surfaces as an error from
/// `open_service`, and an already-stopped service skips the stop. The copy
/// [`install_service`] made stays (this exe may be that copy, and cannot
/// delete itself); the next install replaces it.
pub fn uninstall_service() -> anyhow::Result<()> {
    uninstall_service_named(SERVICE_NAME)?;
    tracing::info!(
        service = SERVICE_NAME,
        "uninstalled helper service; its exe was not deleted"
    );
    Ok(())
}

/// [`uninstall_service`] for a chosen service name.
fn uninstall_service_named(name: &str) -> anyhow::Result<()> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .context("open the service control manager (requires elevation)")?;
    let service_access = ServiceAccess::QUERY_STATUS | ServiceAccess::STOP | ServiceAccess::DELETE;
    let service = manager
        .open_service(name, service_access)
        .context("open the helper service (is it installed?)")?;

    // Stop before delete so the binary isn't pinned by a running instance.
    let status = service.query_status().context("query service status")?;
    if status.current_state != ServiceState::Stopped {
        if let Err(e) = service.stop() {
            tracing::warn!(error = %e, "stop before delete failed; deleting anyway");
        }
        // Poll briefly so `uninstall` is synchronous for the operator (the SCM
        // only finishes the delete once the service is stopped + its last handle
        // closes).
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(500));
            let stopped = service
                .query_status()
                .map(|s| s.current_state == ServiceState::Stopped)
                .unwrap_or(true);
            if stopped {
                break;
            }
        }
    }

    service.delete().context("delete the helper service")
}

/// Resolve the `proxd` path for the daemon logon task: an explicit `--proxd`
/// argument wins (and must exist); otherwise a sibling `proxd.exe` next to the
/// helper exe (the expected co-located install layout). No deeper search — the
/// installer knows where it put `proxd`.
fn resolve_proxd_path(explicit: Option<&str>) -> anyhow::Result<PathBuf> {
    if let Some(p) = explicit {
        let path = PathBuf::from(p);
        if !path.exists() {
            anyhow::bail!("proxd not found at {}", path.display());
        }
        return Ok(path);
    }
    let exe = std::env::current_exe().context("resolve the helper's own exe path")?;
    let sibling = exe
        .parent()
        .map(|d| d.join("proxd.exe"))
        .ok_or_else(|| anyhow::anyhow!("helper exe has no parent directory"))?;
    if sibling.exists() {
        return Ok(sibling);
    }
    anyhow::bail!(
        "no proxd.exe beside the helper ({}); pass --proxd <path>",
        sibling.display()
    )
}

/// Register the per-user daemon (`proxd`) as a **logon scheduled task** at the
/// LIMITED (medium-integrity) run level — the Windows analog of the macOS
/// LaunchAgent / systemd user service for the daemon itself. The daemon must NOT
/// be elevated (the whole point of the helper/daemon split), so this is the
/// minimal, unprivileged-by-design mechanism: it shells `schtasks` (no `unsafe`,
/// no extra dep).
///
/// Minimal by intent (the task is "don't over-build"): the task runs at the
/// current user's logon. Operators who want to scope it to a specific account or
/// tweak triggers can edit the task or re-run `schtasks` by hand; this is the
/// convenience path, not the only one.
pub fn install_daemon_task(proxd: Option<&str>) -> anyhow::Result<()> {
    let proxd_path = resolve_proxd_path(proxd)?;
    // `/tr` is a single quoted token so a space-bearing install path parses inside
    // schtasks (we pass args without a shell, so the quotes must be literal in the
    // value); `/rl LIMITED` keeps the daemon at medium integrity; `/f` overwrites
    // an existing task (idempotent re-install).
    let tr = format!("\"{}\"", proxd_path.display());
    let status = Command::new("schtasks")
        .arg("/create")
        .arg("/tn")
        .arg(DAEMON_TASK_NAME)
        .arg("/tr")
        .arg(&tr)
        .arg("/sc")
        .arg("onlogon")
        .arg("/rl")
        .arg("LIMITED")
        .arg("/f")
        .status()
        .context("spawn `schtasks /create` (is it on PATH?)")?;
    if !status.success() {
        anyhow::bail!("schtasks /create exited with {status}");
    }
    tracing::info!(
        task = DAEMON_TASK_NAME,
        proxd = %proxd_path.display(),
        "installed per-user daemon logon task (LIMITED run level)"
    );
    Ok(())
}

/// Remove the per-user daemon logon scheduled task ([`install_daemon_task`]).
pub fn uninstall_daemon_task() -> anyhow::Result<()> {
    let status = Command::new("schtasks")
        .arg("/delete")
        .arg("/tn")
        .arg(DAEMON_TASK_NAME)
        .arg("/f")
        .status()
        .context("spawn `schtasks /delete` (is it on PATH?)")?;
    if !status.success() {
        anyhow::bail!("schtasks /delete exited with {status}");
    }
    tracing::info!(
        task = DAEMON_TASK_NAME,
        "removed per-user daemon logon task"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own, removed at drop.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const EVERYONE: &str = "S-1-1-0";

    /// Let Everyone change `path`, by an entry of its own (`grant`: `F` for a
    /// file, `(OI)(CI)F` for a folder that hands it down).
    fn open_to_everyone(path: &Path, grant: &str) {
        let status = Command::new("icacls")
            .arg(path)
            .args(["/grant", &format!("*{EVERYONE}:{grant}")])
            .status()
            .expect("INSTRUMENT: icacls runs");
        assert!(status.success(), "INSTRUMENT: icacls /grant");
        assert!(
            allowed(path).iter().any(|sid| sid == EVERYONE),
            "INSTRUMENT: the entry is on {}",
            path.display()
        );
    }

    /// [`prepare_service`] with the arguments these tests do not vary.
    fn prepare(source: &Path, folder: &Path) -> anyhow::Result<ServiceInfo> {
        prepare_service("test", source, folder, "S-1-5-18", "LocalSystem", None)
    }

    /// A downloaded helper that Everyone can change, in a folder of its own.
    fn download(name: &str) -> (Folder, PathBuf) {
        let downloads = Folder::new(name);
        let source = downloads.0.join("helper-download.exe");
        std::fs::write(&source, b"the new helper").unwrap();
        open_to_everyone(&source, "F");
        (downloads, source)
    }

    /// The SIDs `path`'s access list lets in.
    fn allowed(path: &Path) -> Vec<String> {
        let read = proxenos_ipc::read_object_security(path).unwrap();
        let dacl = read.security().dacl.clone().expect("a DACL");
        dacl.into_iter()
            .filter_map(|entry| match entry {
                proxenos_ipc::DaclEntry::Allow { sid, .. } => Some(sid),
                proxenos_ipc::DaclEntry::Deny => None,
                proxenos_ipc::DaclEntry::Other(kind) => panic!("ACE type {kind}"),
            })
            .collect()
    }

    /// Owed release-readiness/t9/20: the service is described with the copy's
    /// path, never the path the installer was run from. Everyone may change the
    /// source, an older folder and the copy in it; none of the three entries
    /// reaches the new folder or the new copy.
    #[test]
    fn the_service_runs_a_new_copy_in_a_new_folder() {
        let (_downloads, source) = download("proxenos-t9-20-source");
        let root = Folder::new("proxenos-t9-20-root");
        let folder = root.0.join("Proxenos");
        std::fs::create_dir(&folder).unwrap();
        open_to_everyone(&folder, "(OI)(CI)F");
        let older = folder.join(INSTALLED_EXE);
        std::fs::write(&older, b"an older, longer helper").unwrap();
        open_to_everyone(&older, "F");

        let info = prepare(&source, &folder).expect("prepared");
        assert_eq!(info.executable_path, folder.join(INSTALLED_EXE));
        assert_eq!(
            std::fs::read(&info.executable_path).unwrap(),
            b"the new helper"
        );
        for path in [&folder, &info.executable_path] {
            let sids = allowed(path);
            assert!(
                !sids.iter().any(|sid| sid == EVERYONE),
                "{path:?}: {sids:?}"
            );
        }
    }

    /// The installed copy cannot install itself: someone may have moved the
    /// file there, and it would keep that person's right to change it.
    #[test]
    fn an_install_from_the_installed_copy_is_refused() {
        let root = Folder::new("proxenos-t9-20-itself");
        let folder = root.0.join("Proxenos");
        std::fs::create_dir(&folder).unwrap();
        let copy = folder.join(INSTALLED_EXE);
        std::fs::write(&copy, b"moved here").unwrap();
        let refusal = prepare(&copy, &folder).expect_err("refused").to_string();
        assert_eq!(
            refusal,
            format!(
                "{} is the installed copy. Run install-service from the new build, in another \
                 folder.",
                copy.display()
            )
        );
        assert_eq!(std::fs::read(&copy).unwrap(), b"moved here");
    }

    /// The folder is made new, so it may hold nothing but the helper. That is
    /// judged first: the older helper is still there after the refusal.
    #[test]
    fn a_folder_holding_another_file_is_refused_untouched() {
        let (_downloads, source) = download("proxenos-t9-20-other-source");
        let root = Folder::new("proxenos-t9-20-other");
        let folder = root.0.join("Proxenos");
        std::fs::create_dir(&folder).unwrap();
        for name in [INSTALLED_EXE, "proxd.exe"] {
            std::fs::write(folder.join(name), b"older").unwrap();
        }
        let refusal = prepare(&source, &folder).expect_err("refused").to_string();
        assert_eq!(
            refusal,
            format!(
                "{} holds proxd.exe besides the helper. Move it out, then run install-service \
                 again.",
                folder.display()
            )
        );
        for name in [INSTALLED_EXE, "proxd.exe"] {
            assert_eq!(std::fs::read(folder.join(name)).unwrap(), b"older");
        }
    }

    /// A process, ended when the test ends.
    struct Running(std::process::Child);

    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Not a check: the helper that the next test runs, until it is ended or
    /// its input closes.
    #[test]
    #[ignore = "run by an_install_over_a_running_helper_is_refused, as its helper"]
    fn a_helper_that_waits() {
        let _ = std::io::stdin().read_line(&mut String::new());
    }

    /// Windows does not delete an exe that runs, so the install is refused, says
    /// what to do, and leaves the exe where it is.
    #[test]
    fn an_install_over_a_running_helper_is_refused() {
        let (_downloads, source) = download("proxenos-t9-20-running-source");
        let root = Folder::new("proxenos-t9-20-running");
        let folder = root.0.join("Proxenos");
        std::fs::create_dir(&folder).unwrap();
        let older = folder.join(INSTALLED_EXE);
        std::fs::copy(std::env::current_exe().unwrap(), &older).unwrap();
        let mut running = Running(
            Command::new(&older)
                .args([
                    "--ignored",
                    "--exact",
                    "service::tests::a_helper_that_waits",
                ])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .spawn()
                .expect("INSTRUMENT: the older helper runs"),
        );

        let refusal = prepare(&source, &folder).expect_err("refused").to_string();
        assert!(
            running.0.try_wait().unwrap().is_none(),
            "INSTRUMENT: the older helper still runs"
        );
        assert_eq!(
            refusal,
            format!(
                "remove the older {} (if the helper service is running, run uninstall-service first)",
                folder.display()
            )
        );
        assert!(older.exists(), "the running helper's exe is gone");
    }

    /// A link in the folder's place goes, and what it leads to stays: the
    /// folder is then a real one.
    #[test]
    fn a_link_in_the_folders_place_is_replaced_and_not_followed() {
        let (_downloads, source) = download("proxenos-t9-20-link-source");
        let root = Folder::new("proxenos-t9-20-link");
        let elsewhere = root.0.join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::write(elsewhere.join(INSTALLED_EXE), b"not ours").unwrap();
        let folder = root.0.join("Proxenos");
        // A junction: it needs no privilege, as a symbolic link does.
        let status = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&folder, &elsewhere])
            .status()
            .expect("INSTRUMENT: cmd runs");
        assert!(status.success(), "INSTRUMENT: mklink /J");

        prepare(&source, &folder).expect("prepared");
        assert_eq!(
            std::fs::read(elsewhere.join(INSTALLED_EXE)).unwrap(),
            b"not ours"
        );
        assert!(std::fs::symlink_metadata(&folder).unwrap().is_dir());
        assert_eq!(
            std::fs::read(folder.join(INSTALLED_EXE)).unwrap(),
            b"the new helper"
        );
    }

    /// A copy that fails leaves no service description, so nothing is
    /// registered: here the folder's name is taken by a file.
    #[test]
    fn a_failed_copy_describes_no_service() {
        let root = Folder::new("proxenos-t9-20-blocked");
        let blocked = root.0.join("Proxenos");
        std::fs::write(&blocked, b"").unwrap();
        let source = std::env::current_exe().unwrap();
        prepare(&source, &blocked).expect_err("no folder, no service");
    }

    /// The real install, under a test name and a test folder in Program
    /// Files: the service manager holds the copy's path, and both the copy
    /// and its folder belong to an administrator account and let in only the
    /// principals Program Files hands down. The access lists are printed too:
    /// the SIDs do not say that Users may only read. The service is never
    /// started, and vmcompute's start type is not touched.
    #[test]
    #[ignore = "needs an elevated token on a Windows host (owed release-readiness/t9/20)"]
    fn an_installed_service_runs_a_copy_in_program_files() {
        const NAME: &str = "proxenos-hcs-helper-test-t9-20";
        let folder = Folder(
            proxenos_hcs::program_files_dir()
                .unwrap()
                .join("Proxenos-test-t9-20"),
        );
        assert!(!folder.0.exists(), "INSTRUMENT: a previous run's folder");
        let installed = install_service_in(NAME, &folder.0, "S-1-5-18", "LocalSystem", None)
            .expect("installed");
        let registered =
            ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
                .and_then(|manager| manager.open_service(NAME, ServiceAccess::QUERY_CONFIG))
                .and_then(|service| service.query_config());
        // Before any assertion, so a failing one leaves no service behind.
        uninstall_service_named(NAME).expect("the test service is removed");

        // The registered command line: the copy's path, then its arguments.
        let command = registered.unwrap().executable_path;
        // Quoted, or the space in "Program Files" would let Windows try
        // `C:\Program.exe` first.
        let command = command.to_string_lossy();
        assert!(
            command.starts_with(&format!("\"{}\" ", installed.display())),
            "{command} runs {}",
            installed.display()
        );
        for path in [&folder.0, &installed] {
            let listing = Command::new("icacls").arg(path).output().unwrap();
            eprintln!("{}", String::from_utf8_lossy(&listing.stdout));
            let owner = proxenos_hcs::file_owner_sid(path).unwrap();
            assert!(
                ["S-1-5-32-544", "S-1-5-18"].contains(&owner.as_str()),
                "{} is owned by {owner}",
                path.display()
            );
            for sid in allowed(path) {
                assert!(
                    [
                        "S-1-5-18",     // SYSTEM
                        "S-1-5-32-544", // Administrators
                        "S-1-5-32-545", // Users
                        "S-1-3-0",      // CREATOR OWNER
                        "S-1-15-2-1",   // all application packages
                        "S-1-15-2-2",   // all restricted application packages
                        // TrustedInstaller
                        "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464",
                    ]
                    .contains(&sid.as_str()),
                    "{} lets in {sid}",
                    path.display()
                );
            }
        }
    }

    #[test]
    fn local_system_maps_to_none_account() {
        // LocalSystem (and its spellings / the empty default) → None, the Win32
        // representation of the SCM default account.
        assert!(resolve_account("LocalSystem").is_none());
        assert!(resolve_account("localsystem").is_none());
        assert!(resolve_account("SYSTEM").is_none());
        assert!(resolve_account("").is_none());
        // A named account is passed through verbatim.
        assert_eq!(
            resolve_account("NT AUTHORITY\\LocalService"),
            Some(OsString::from("NT AUTHORITY\\LocalService"))
        );
    }

    #[test]
    fn explicit_proxd_must_exist() {
        // A non-existent explicit path is an error (not silently ignored).
        let err = resolve_proxd_path(Some("Z:\\nope\\proxd.exe")).unwrap_err();
        assert!(err.to_string().contains("proxd not found"));
        // An existing explicit path resolves to itself — use the test binary's own
        // path (guaranteed to exist) rather than pulling in a tempfile dev-dep.
        let real = std::env::current_exe().unwrap();
        let got = resolve_proxd_path(Some(&real.display().to_string())).unwrap();
        assert_eq!(got, real);
    }
}
