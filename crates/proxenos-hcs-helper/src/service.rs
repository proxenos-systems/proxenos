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
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::Context;
use proxenos_ipc::{BUILTIN_ADMINISTRATORS_SID, ProgramStep};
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

/// Lets others read a file that is open, and nothing else (winnt.h).
const FILE_SHARE_READ: u32 = 1;

/// Open the helper exe `given`, have `judge` look at that path and at the full
/// one ([`judge_program`]), and return the open file and the full path: what was
/// judged is what is copied (owed release-readiness/t9/156). Opened first,
/// because while it is open this way nobody can write or rename the file, or
/// rename its folder. But then nothing had been judged yet, and a link put on the
/// path for that moment may have led to another file. So at the end the open file
/// must be the one at that path.
fn open_judged(
    given: &Path,
    judge: impl FnMut(&Path) -> anyhow::Result<()>,
) -> anyhow::Result<(File, PathBuf)> {
    let source = resolve_program(given)?;
    let from = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&source)
        .with_context(|| format!("open {} for this command alone", source.display()))?;
    judge_program(given, &source, judge)?;
    refuse_another_file(&from, &source)?;
    Ok((from, source))
}

/// Refuse the open file `from` when it does not lie at `source`, a path from
/// [`resolve_program`].
fn refuse_another_file(from: &File, source: &Path) -> anyhow::Result<()> {
    let opened = proxenos_ipc::opened_path(from)
        .with_context(|| format!("find where {} was opened", source.display()))?;
    if on_a_drive(&opened).as_deref() != Some(source) {
        anyhow::bail!(
            "{} was swapped while this command ran: it led to {}",
            source.display(),
            opened.display()
        );
    }
    Ok(())
}

/// A folder that [`place_helper`] is to make, and what tells it who can change that
/// folder once it is there, a line for each.
struct NewFolder<'a> {
    path: &'a Path,
    others: &'a dyn Fn(&Path) -> anyhow::Result<Vec<String>>,
}

impl<'a> NewFolder<'a> {
    /// An install's folder: nobody but Windows' own accounts may be able to change it,
    /// or the copy by what the folder hands down to it.
    /// The caller's own account is not one of them: without elevation it must not be
    /// able to change what runs as LocalSystem.
    fn for_install(path: &'a Path) -> Self {
        Self {
            path,
            others: &|new| others_at(new, ProgramStep::NewDirectory, BUILTIN_ADMINISTRATORS_SID),
        }
    }
}

/// Put a copy of the helper exe, open as `from`, in the new `folder` and return the
/// copy's path. `source` is where it lies; it is not opened again.
///
/// Folder and copy are both made new, so their access lists are what the
/// folder above hands down, never those of the source or of anything older. Their
/// owner is what the process's token says, and that is not always Administrators:
/// Cygwin's runtime, which Git Bash and MSYS2 have too, sets it to the user, also in
/// an elevated prompt (read in its sources). An owner can always change the access
/// list. So once the folder is there, and before the copy, it is looked at; if
/// somebody else can change it, or the look fails, it is deleted and nothing is
/// installed.
///
/// Whatever already has the folder's name is refused and left alone: this runs as
/// administrator, and a user may be able to change what is there, so nothing but
/// the folder made here is deleted, and that only while it is empty. The deletion
/// goes by name: somebody who can change the new folder may have put another empty
/// folder or a link in its place, and then that is deleted, but nothing a link leads to.
///
/// **Not covered:** somebody who could change the new folder, opened it, or put
/// something in it, before the look, and has given up every right to it by then.
/// Nor somebody with rights on Program Files itself that the new folder does not
/// inherit: they could move the folder away. By default Windows gives such rights
/// to its own accounts alone.
///
/// If the copy, or a later step of the install, fails, the new folder stays, and
/// the next install refuses it like any other.
fn place_helper(
    mut from: &File,
    source: &Path,
    NewFolder {
        path: folder,
        others,
    }: NewFolder<'_>,
) -> anyhow::Result<PathBuf> {
    let installed = folder.join(INSTALLED_EXE);
    // The first write, and the only check of the name: it fails if anything has it,
    // a link included, so nothing can change between a look and an act.
    if let Err(e) = std::fs::create_dir(folder) {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(e).with_context(|| format!("create {}", folder.display()));
        }
        // Not the advice below: it would have this exe deleted.
        if installed
            .canonicalize()
            .is_ok_and(|there| source.canonicalize().is_ok_and(|this| this == there))
        {
            anyhow::bail!(
                "{} is the installed copy. Run install-service from the new build, in another folder.",
                installed.display()
            );
        }
        anyhow::bail!(
            "{} is already there. If the helper service is installed, run uninstall-service first. \
             Move out anything you want to keep, delete the folder, then run install-service again.",
            folder.display()
        );
    }
    let looked = others(folder);
    if !looked.as_ref().is_ok_and(Vec::is_empty) {
        let left = match std::fs::remove_dir(folder) {
            Ok(()) => "Nothing was installed, and the new folder is gone again.".to_owned(),
            Err(e) => format!("Nothing was installed. Delete the new folder by hand: {e}."),
        };
        let others = match looked {
            Ok(others) => others,
            Err(e) => anyhow::bail!("{left} The reason: {e:#}."),
        };
        anyhow::bail!(
            "another account may be able to change {}:\n{}\n{left} If this is the account that ran \
             this command, run install-service from the Command Prompt or PowerShell, started with \
             \"Run as administrator\": Git Bash, MSYS2 and Cygwin can give new files to your own \
             account even then, and any program of yours could change the helper. Otherwise, look \
             at who has rights on Program Files.",
            folder.display(),
            others.join("\n")
        );
    }
    let mut copy = || -> std::io::Result<()> {
        let mut to = File::create_new(&installed)?;
        std::io::copy(&mut from, &mut to)?;
        to.sync_all()
    };
    copy().with_context(|| format!("copy {} to {}", source.display(), installed.display()))?;
    Ok(installed)
}

/// Copy `source` into `folder`, if `judge` lets it pass ([`open_judged`]), and
/// describe the service that runs the copy. Without a copy there is no
/// description, so nothing can be registered.
fn prepare_service(
    name: &str,
    source: &Path,
    folder: NewFolder<'_>,
    allow_sid: &str,
    account: &str,
    pipe: Option<&str>,
    judge: impl FnMut(&Path) -> anyhow::Result<()>,
) -> anyhow::Result<ServiceInfo> {
    let (from, source) = open_judged(source, judge)?;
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
        executable_path: place_helper(&from, &source, folder)?,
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
/// there or rename a folder above it (owed release-readiness/t9/20). A folder
/// that is already there is refused, and so is a new one that anybody else could
/// change (`place_helper`). The
/// ImagePath is `<the copy> run-service --allow-sid <sid> [--pipe <p>]`, so the
/// service starts the dispatcher and reads its config from those (reliable)
/// ImagePath args.
///
/// This exe is refused when an account other than the caller's and Windows' own
/// can change it, its folder or a folder above it, when a link leads to it, or
/// when it is not on a drive of this machine (owed release-readiness/t9/156). It
/// is opened first, so that what was looked at is what is copied (`open_judged`).
/// An `sc.exe` or a DLL put beside this exe is not used: Windows' own programs are
/// started by their full path, and DLLs come from the system folder (`build.rs`,
/// `main`), unless an administrator has turned DLL redirection back on for the
/// whole machine.
///
/// **Not covered:** an exe that was swapped before it was started. It is another
/// program, and none of this runs. Nor one that was swapped after the start and
/// before it is opened here, if whoever did it has given up every right to it, its
/// folder and the folders above by the time these are looked at.
///
/// `account` defaults to `LocalSystem` at the CLI layer. **Privilege floor:** the
/// helper needs the HCS VM-lifecycle rights and has to add shared folders with the
/// connecting user's token (owed release-readiness/t6/03), which `LocalSystem` can; the
/// narrower target is the `Hyper-V Administrators` group (`S-1-5-32-578`; whether an
/// account in that group can add the shares was not measured). That is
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
    let caller = proxenos_hcs::current_user_sid().context("find this account's SID")?;
    let judge = |source: &Path| refuse_if_others_can_change(source, &caller);
    let folder = NewFolder::for_install(folder);
    let service_info = prepare_service(name, &source, folder, allow_sid, account, pipe, judge)?;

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
/// holds SCM rights): the helper install still succeeds if this can't be applied.
/// When `sc.exe` ran and failed, the warning prints the command to run by hand;
/// `proxenos-doctor virtualization` reports a stopped HCS.
fn ensure_vmcompute_autostart() {
    match vmcompute_autostart_command().and_then(|mut sc| Ok((sc.output()?, sc))) {
        Ok((out, _)) if out.status.success() => {
            tracing::info!("set vmcompute (Host Compute Service) to auto-start");
        }
        Ok((out, sc)) => {
            tracing::warn!(
                code = out.status.code(),
                detail = %String::from_utf8_lossy(&out.stdout).trim_end(),
                // The full path here too: `cmd` looks for a bare `sc` in the
                // current folder first, and in Windows PowerShell it is an alias.
                "could not set vmcompute to auto-start; run \
                 `{} config vmcompute start= auto` \
                 manually so the HCS tier survives a reboot",
                sc.get_program().display()
            );
        }
        Err(e) => {
            tracing::warn!(
                error = format!("{e:#}"),
                "could not invoke sc.exe to set vmcompute auto-start"
            );
        }
    }
}

fn vmcompute_autostart_command() -> anyhow::Result<Command> {
    let mut sc = windows_program("sc.exe")?;
    sc.args(["config", "vmcompute", "start=", "auto"]);
    Ok(sc)
}

/// One of Windows' own programs, by its full path. For a bare name Rust looks in
/// this exe's own folder first, and whoever can write there would choose what an
/// administrator runs (owed release-readiness/t9/156).
fn windows_program(name: &str) -> anyhow::Result<Command> {
    let folder = proxenos_ipc::system_dir().context("find the Windows system folder")?;
    Ok(Command::new(folder.join(name)))
}

/// Stop (best-effort) + delete the helper Windows service (requires elevation).
/// Idempotent enough for an operator: a missing service surfaces as an error from
/// `open_service`, and an already-stopped service skips the stop. The copy
/// [`install_service`] made stays (this exe may be that copy, and cannot
/// delete itself). The next install refuses while its folder is there, so an
/// administrator deletes the folder by hand first.
pub fn uninstall_service() -> anyhow::Result<()> {
    uninstall_service_named(SERVICE_NAME)?;
    tracing::info!(
        service = SERVICE_NAME,
        "uninstalled helper service; its exe was not deleted. Before the next install-service, \
         delete the Proxenos folder in Program Files if it is there"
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
/// helper exe that runs, as in a build's folder. The installed copy in Program
/// Files has none beside it, so from there `--proxd` is needed. No deeper
/// search — the installer knows where it put `proxd`.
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

/// The full path of `program`, every link on it followed, as other programs read
/// a path: a drive letter and no `\\?\`. Refused when the program is not on a
/// drive of this machine: who can change a file on a share is the server's to say.
fn resolve_program(program: &Path) -> anyhow::Result<PathBuf> {
    let resolved = program
        .canonicalize()
        .with_context(|| format!("find the full path of {}", program.display()))?;
    let full = on_a_drive(&resolved).with_context(|| {
        format!(
            "{} is not on a drive of this machine ({}). Get it from a source that you trust, into \
             a folder of your own, and use that one.",
            program.display(),
            resolved.display()
        )
    })?;
    // Without `\\?\` Windows reads some names differently, such as one that ends
    // in a dot. The folders above are compared too, each by its own path, as they
    // are looked at later: Windows drops a space at the end of a path, but not at
    // the end of a name in its middle, so another folder would be looked at.
    let same = full
        .ancestors()
        .zip(resolved.ancestors())
        .all(|(plain, real)| plain.canonicalize().is_ok_and(|read| read == real));
    if !same {
        anyhow::bail!(
            "{} cannot be used: Windows reads a name on this path differently, such as one that \
             ends in a dot or a space",
            resolved.display()
        );
    }
    Ok(full)
}

/// `resolved`, a path that `canonicalize` returned, without its `\\?\`: `None`
/// when it starts with anything but a drive letter.
fn on_a_drive(resolved: &Path) -> Option<PathBuf> {
    let mut parts = resolved.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return None;
    };
    let Prefix::VerbatimDisk(letter) = prefix.kind() else {
        return None;
    };
    let mut full = PathBuf::from(format!("{}:", char::from(letter)));
    full.extend(parts);
    Some(full)
}

/// Have `judge` look at a program's path as it was `given`, and at `resolved`,
/// where [`resolve_program`] found it to lead. The second alone is not enough:
/// whoever can change a link on the first decides which program is meant (owed
/// release-readiness/t9/156).
fn judge_program(
    given: &Path,
    resolved: &Path,
    mut judge: impl FnMut(&Path) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let given = std::path::absolute(given)
        .with_context(|| format!("find the full path of {}", given.display()))?;
    // Windows may read such a name without its end, so another folder than the
    // one on the way would be looked at.
    let trimmed = given.components().any(|part| {
        matches!(part, Component::Normal(name)
            if matches!(name.as_encoded_bytes().last(), Some(b'.' | b' ')))
    });
    let leads = format!("{} leads to {}", given.display(), resolved.display());
    // First, so that the advice below names a path that has just passed. A refusal
    // here says how the path as given led to this one, and gives no advice.
    judge(resolved).map_err(|refusal| {
        if given == resolved {
            return refusal;
        }
        refusal.context(leads.clone())
    })?;
    let as_given = if trimmed {
        Err(anyhow::anyhow!("a name on it ends in a dot or a space"))
    } else {
        judge(&given)
    };
    as_given.map_err(|refusal| {
        if given == resolved {
            return refusal;
        }
        refusal.context(format!(
            "{leads}. If that is the program you mean, start it or name it by that path"
        ))
    })?;
    // Nobody else can change either path now. But a link may have been on the
    // first when it was resolved, and be gone since.
    let now = resolve_program(&given)?;
    if now != resolved {
        anyhow::bail!(
            "{} was swapped while this command ran: it led to {}, and now to {}",
            given.display(),
            resolved.display(),
            now.display()
        );
    }
    Ok(())
}

/// Refuse `program`, a full path, when an account other than `account` and
/// Windows' own can change it, its folder or a folder above it
/// ([`proxenos_ipc::others_who_can_change`]; owed release-readiness/t9/156).
/// Every such account is named, so one look at the message is enough to repair it.
/// A link on the path is refused, whoever made it, and so is a folder that a
/// whole volume is mounted at. That refusal names the first link and nothing else.
///
/// This is one look, now. Somebody who had the right earlier may have used it,
/// and a file or folder that they opened before keeps the rights it was opened
/// with. Other files that already lie beside the program are not looked at one by
/// one. And it is a look at the disk that is there now: on one that can be taken
/// out, whoever puts another in its place decides what lies at this path.
fn refuse_if_others_can_change(program: &Path, account: &str) -> anyhow::Result<()> {
    let mut found = Vec::new();
    for (path, step) in program_steps(program) {
        found.extend(others_at(path, step, account)?);
    }
    if found.is_empty() {
        return Ok(());
    }
    anyhow::bail!(
        "another account may be able to change what runs from {}:\n{}\nThey may have changed it \
         already. Get it again, into a folder that only you can change, such as one under your \
         user folder, and use that one.",
        program.display(),
        found.join("\n")
    )
}

/// Who, besides `account` and Windows' own, can change what runs from `path`, one
/// step of a program's path, a line of a refusal for each
/// ([`proxenos_ipc::others_who_can_change`]).
fn others_at(path: &Path, step: ProgramStep, account: &str) -> anyhow::Result<Vec<String>> {
    let read = proxenos_ipc::read_object_security_no_link(path)
        .with_context(|| format!("read who can change {}", path.display()))?;
    let others = proxenos_ipc::others_who_can_change(read.security(), step, account);
    Ok(others
        .iter()
        .map(|other| format!("  {}: {}", path.display(), read.describe(other)))
        .collect())
}

/// Every step of `program`, a full path, and what it is. The drive's root comes
/// first: once nobody else can replace a folder, what is read below it stays where
/// it was read.
///
/// The root of a drive letter that `subst` made is a folder that can be renamed.
/// [`judge_program`] looks at the resolved path too, and there it is a folder.
fn program_steps(program: &Path) -> Vec<(&Path, ProgramStep)> {
    let mut steps: Vec<_> = program
        .ancestors()
        .enumerate()
        .map(|(up, path)| {
            let step = match up {
                0 => ProgramStep::Program,
                1 => ProgramStep::Directory,
                _ if path.parent().is_none() => ProgramStep::Root,
                _ => ProgramStep::DirectoryAbove,
            };
            (path, step)
        })
        .collect();
    steps.reverse();
    steps
}

/// Register the per-user daemon (`proxd`) as a **logon scheduled task** at the
/// LIMITED (medium-integrity) run level — the Windows analog of the macOS
/// LaunchAgent / systemd user service for the daemon itself. The daemon must NOT
/// be elevated (the whole point of the helper/daemon split), so this is the
/// minimal, unprivileged-by-design mechanism: it shells `schtasks` (no `unsafe`,
/// no extra dep).
///
/// The task runs `proxd` from where it lies, at every logon, as the account that
/// runs this command. So a `proxd` that another account can change, or that a
/// link leads to, is refused, and the task gets the full path that was looked at.
/// A task that is there already is not looked at. When this command runs again it
/// looks at the `proxd` it is given then, and if it refuses, the old task stays.
///
/// Minimal by intent (the task is "don't over-build"): the task runs at the
/// current user's logon. Operators who want to scope it to a specific account or
/// tweak triggers can edit the task or re-run `schtasks` by hand; this is the
/// convenience path, not the only one.
pub fn install_daemon_task(proxd: Option<&str>) -> anyhow::Result<()> {
    let account = proxenos_hcs::current_user_sid().context("find this account's SID")?;
    let (proxd_path, mut create) = daemon_task(proxd, &account)?;
    let status = create.status().context("spawn `schtasks /create`")?;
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

/// The `proxd` that the logon task will run, by its full path, and the command
/// that registers it. There is none for a `proxd` that another account can
/// change.
fn daemon_task(proxd: Option<&str>, account: &str) -> anyhow::Result<(PathBuf, Command)> {
    let given = resolve_proxd_path(proxd)?;
    let program = resolve_program(&given)?;
    judge_program(&given, &program, |path| {
        refuse_if_others_can_change(path, account)
    })?;
    let create = create_daemon_task_command(&program)?;
    Ok((program, create))
}

fn create_daemon_task_command(proxd: &Path) -> anyhow::Result<Command> {
    // `/tr` is a single quoted token so a space-bearing install path parses inside
    // schtasks (we pass args without a shell, so the quotes must be literal in the
    // value); `/rl LIMITED` keeps the daemon at medium integrity; `/f` overwrites
    // an existing task (idempotent re-install).
    let tr = format!("\"{}\"", proxd.display());
    let mut schtasks = windows_program("schtasks.exe")?;
    schtasks
        .arg("/create")
        .arg("/tn")
        .arg(DAEMON_TASK_NAME)
        .arg("/tr")
        .arg(&tr)
        .arg("/sc")
        .arg("onlogon")
        .arg("/rl")
        .arg("LIMITED")
        .arg("/f");
    Ok(schtasks)
}

/// Remove the per-user daemon logon scheduled task ([`install_daemon_task`]).
pub fn uninstall_daemon_task() -> anyhow::Result<()> {
    let status = delete_daemon_task_command()?
        .status()
        .context("spawn `schtasks /delete`")?;
    if !status.success() {
        anyhow::bail!("schtasks /delete exited with {status}");
    }
    tracing::info!(
        task = DAEMON_TASK_NAME,
        "removed per-user daemon logon task"
    );
    Ok(())
}

fn delete_daemon_task_command() -> anyhow::Result<Command> {
    let mut schtasks = windows_program("schtasks.exe")?;
    schtasks
        .arg("/delete")
        .arg("/tn")
        .arg(DAEMON_TASK_NAME)
        .arg("/f");
    Ok(schtasks)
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

    /// Let Everyone change the file `path`, by an entry of its own.
    fn open_to_everyone(path: &Path) {
        let status = Command::new("icacls")
            .arg(path)
            .args(["/grant", &format!("*{EVERYONE}:F")])
            .status()
            .expect("INSTRUMENT: icacls runs");
        assert!(status.success(), "INSTRUMENT: icacls /grant");
        assert!(
            allowed(path).iter().any(|sid| sid == EVERYONE),
            "INSTRUMENT: the entry is on {}",
            path.display()
        );
    }

    /// A new folder that passes, whoever can change it: the temp folder's access list
    /// is the machine's, and what this account makes there may belong to it.
    fn passes(path: &Path) -> NewFolder<'_> {
        NewFolder {
            path,
            others: &|_| Ok(Vec::new()),
        }
    }

    /// [`prepare_service`] with the arguments these tests do not vary, and a
    /// judge of the test's own.
    fn prepare_judged(
        source: &Path,
        folder: &Path,
        judge: impl FnMut(&Path) -> anyhow::Result<()>,
    ) -> anyhow::Result<ServiceInfo> {
        prepare_in(source, passes(folder), judge)
    }

    /// The same with the new folder's look of the test's own.
    fn prepare_in(
        source: &Path,
        folder: NewFolder<'_>,
        judge: impl FnMut(&Path) -> anyhow::Result<()>,
    ) -> anyhow::Result<ServiceInfo> {
        prepare_service(
            "test",
            source,
            folder,
            "S-1-5-18",
            "LocalSystem",
            None,
            judge,
        )
    }

    /// The same for a source that passes, wherever it lies.
    fn prepare(source: &Path, folder: &Path) -> anyhow::Result<ServiceInfo> {
        prepare_judged(source, folder, |_| Ok(()))
    }

    /// A downloaded helper that Everyone can change, in a folder of its own.
    fn download(name: &str) -> (Folder, PathBuf) {
        let downloads = Folder::new(name);
        let source = downloads.0.join("helper-download.exe");
        std::fs::write(&source, b"the new helper").unwrap();
        open_to_everyone(&source);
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
    /// source; that entry does not reach the new folder or the new copy.
    #[test]
    fn the_service_runs_a_new_copy_in_a_new_folder() {
        let (_downloads, source) = download("proxenos-t9-20-source");
        let root = Folder::new("proxenos-t9-20-root");
        let folder = root.0.join("Proxenos");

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

    /// Whatever has the folder's name already, a folder, a link or a file, is
    /// refused and left as it was.
    #[test]
    fn anything_in_the_folders_place_is_refused_untouched() {
        let (_downloads, source) = download("proxenos-t9-20-taken-source");
        let root = Folder::new("proxenos-t9-20-taken");
        let folder = root.0.join("folder");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("proxd.exe"), b"older").unwrap();
        let elsewhere = root.0.join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("proxd.exe"), b"not ours").unwrap();
        let link = root.0.join("link");
        mklink_junction(&link, &elsewhere);
        let taken = root.0.join("file");
        std::fs::write(&taken, b"a file").unwrap();

        for place in [&folder, &link, &taken] {
            let refusal = prepare(&source, place).expect_err("refused").to_string();
            assert_eq!(
                refusal,
                format!(
                    "{} is already there. If the helper service is installed, run \
                     uninstall-service first. Move out anything you want to keep, delete the \
                     folder, then run install-service again.",
                    place.display()
                )
            );
        }
        for (kept, holds) in [(&folder, b"older".as_slice()), (&elsewhere, b"not ours")] {
            let names: Vec<_> = std::fs::read_dir(kept)
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();
            assert_eq!(names, ["proxd.exe"]);
            assert_eq!(std::fs::read(kept.join("proxd.exe")).unwrap(), holds);
        }
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(std::fs::read(&taken).unwrap(), b"a file");
    }

    /// A copy that fails leaves no service description, so nothing is
    /// registered. The source opens, the folder and the new file are made; then
    /// the read fails, because another handle holds the source locked. The new
    /// file is there and empty: a failure to make it would say the same.
    #[test]
    fn a_failed_copy_describes_no_service() {
        let (_downloads, source) = download("proxenos-t9-20-locked-source");
        let root = Folder::new("proxenos-t9-20-locked");
        let folder = root.0.join("Proxenos");
        let held = File::open(&source).unwrap();
        held.lock().expect("INSTRUMENT: the source is locked");

        let failure = prepare(&source, &folder)
            .expect_err("no copy, no service")
            .to_string();
        assert_eq!(
            failure,
            format!(
                "copy {} to {}",
                resolve_program(&source).unwrap().display(),
                folder.join(INSTALLED_EXE).display()
            )
        );
        assert_eq!(std::fs::read(folder.join(INSTALLED_EXE)).unwrap(), b"");
    }

    /// Owed release-readiness/t9/156: the helper is open before it is judged, so
    /// nobody can put another in its place between the look and the copy. The
    /// judge here tries to: it renames the file, then its folder. After the
    /// install both renames go through, so it was the open file that stopped them.
    #[test]
    fn a_helper_cannot_be_swapped_while_it_is_judged() {
        let root = Folder::new("proxenos-t9-156-order");
        let downloads = root.0.join("downloads");
        std::fs::create_dir(&downloads).unwrap();
        let source = downloads.join("helper-download.exe");
        std::fs::write(&source, b"the new helper").unwrap();
        let swap = || {
            [
                std::fs::rename(&source, downloads.join("moved.exe")),
                std::fs::rename(&downloads, root.0.join("moved")),
            ]
        };

        let mut judged = false;
        let info = prepare_judged(&source, &root.0.join("Proxenos"), |_| {
            judged = true;
            let renamed = swap();
            assert!(renamed.iter().all(Result::is_err), "{renamed:?}");
            Ok(())
        })
        .expect("prepared");
        assert!(judged);
        assert_eq!(
            std::fs::read(&info.executable_path).unwrap(),
            b"the new helper"
        );
        let renamed = swap();
        assert!(
            renamed.iter().all(Result::is_ok),
            "INSTRUMENT: nothing else stops them: {renamed:?}"
        );
    }

    /// The file that was opened is the one at the path that was judged, or there
    /// is no install.
    #[test]
    fn a_file_opened_somewhere_else_is_refused() {
        let root = Folder::new("proxenos-t9-156-elsewhere");
        let paths = ["judged.exe", "elsewhere.exe"].map(|name| {
            let path = root.0.join(name);
            std::fs::write(&path, name).unwrap();
            resolve_program(&path).unwrap()
        });
        let [judged, elsewhere] = &paths;
        refuse_another_file(&File::open(judged).unwrap(), judged).unwrap();
        let refusal = refuse_another_file(&File::open(elsewhere).unwrap(), judged)
            .expect_err("refused")
            .to_string();
        assert!(
            refusal.contains("was swapped while this command ran"),
            "{refusal}"
        );
    }

    /// The copy is made from the file that is open, whatever its path holds.
    #[test]
    fn the_copy_is_made_from_the_open_file() {
        let root = Folder::new("proxenos-t9-156-open");
        let opened = root.0.join("opened.exe");
        std::fs::write(&opened, b"the judged helper").unwrap();
        let path = root.0.join("path.exe");
        std::fs::write(&path, b"another program").unwrap();
        let installed = place_helper(
            &File::open(&opened).unwrap(),
            &path,
            passes(&root.0.join("Proxenos")),
        )
        .unwrap();
        assert_eq!(std::fs::read(installed).unwrap(), b"the judged helper");
    }

    /// A helper that Everyone may change, whose folder they may change, or a
    /// folder above it, is not installed: no service is described and no folder
    /// is made. As in the logon task's test, only the place opened here is looked
    /// for.
    #[test]
    fn a_helper_that_another_account_can_change_is_not_installed() {
        for (case, up) in [("file", 0), ("folder", 1), ("above", 2)] {
            let root = Folder::new(&format!("proxenos-t9-156-install-{case}"));
            // Resolved: the temp folder's own path may hold a short name.
            let source = resolve_program(&a_program(&root)).unwrap();
            let opened = source.ancestors().nth(up).unwrap();
            open_to_everyone(opened);
            let folder = root.0.join("Proxenos");
            let refusal = prepare_judged(&source, &folder, |source| {
                refuse_if_others_can_change(source, &account())
            })
            .expect_err(case)
            .to_string();
            assert_only_names_everyone_at(&refusal, opened);
            assert!(!folder.exists(), "{case}");
        }
    }

    /// What a refusal of the new folder says after its first lines and what became of
    /// the folder.
    const ADVICE: &str = " If this is the account that ran this command, run install-service from \
         the Command Prompt or PowerShell, started with \"Run as administrator\": Git Bash, MSYS2 \
         and Cygwin can give new files to your own account even then, and any program of yours \
         could change the helper. Otherwise, look at who has rights on Program Files.";

    /// A new folder that Everyone may change, by an entry that the folder above hands
    /// down, is deleted again, and no service is described. The look is the
    /// install's own.
    #[test]
    fn a_new_folder_that_another_account_can_change_is_deleted_again() {
        let (_downloads, source) = download("proxenos-new-folder-source");
        let root = Folder::new("proxenos-new-folder");
        let status = Command::new("icacls")
            .arg(&root.0)
            .args(["/grant", &format!("*{EVERYONE}:(OI)(CI)F")])
            .status()
            .expect("INSTRUMENT: icacls runs");
        assert!(status.success(), "INSTRUMENT: icacls /grant");
        let folder = root.0.join("Proxenos");
        let refusal = prepare_in(&source, NewFolder::for_install(&folder), |_| Ok(()))
            .expect_err("refused")
            .to_string();
        let place = folder.display();
        let first = format!("another account may be able to change {place}:\n  {place}: ");
        assert!(refusal.starts_with(&first), "{refusal}");
        assert!(refusal.contains(EVERYONE), "{refusal}");
        let last = format!("\nNothing was installed, and the new folder is gone again.{ADVICE}");
        assert!(refusal.ends_with(&last), "{refusal}");
        assert!(!folder.exists());
    }

    /// An entry for files alone says nothing about the new folder, but the copy would
    /// inherit it: refused as well, by the install's own look.
    #[test]
    fn a_new_folder_that_hands_the_copy_to_another_account_is_deleted_again() {
        let (_downloads, source) = download("proxenos-new-folder-files-source");
        let root = Folder::new("proxenos-new-folder-files");
        let status = Command::new("icacls")
            .arg(&root.0)
            .args(["/grant", &format!("*{EVERYONE}:(OI)(IO)F")])
            .status()
            .expect("INSTRUMENT: icacls runs");
        assert!(status.success(), "INSTRUMENT: icacls /grant");
        let probe = root.0.join("probe");
        std::fs::create_dir(&probe).unwrap();
        let read = proxenos_ipc::read_object_security(&probe).unwrap();
        let flags: Vec<u8> = read
            .security()
            .dacl
            .iter()
            .flatten()
            .filter_map(|entry| match entry {
                proxenos_ipc::DaclEntry::Allow { sid, flags, .. } if sid == EVERYONE => {
                    Some(*flags)
                }
                _ => None,
            })
            .collect();
        // Inherited, for files, and not for the folder itself.
        assert_eq!(
            flags,
            [0x19],
            "INSTRUMENT: what a new folder here gets for Everyone"
        );
        let folder = root.0.join("Proxenos");
        let refusal = prepare_in(&source, NewFolder::for_install(&folder), |_| Ok(()))
            .expect_err("refused")
            .to_string();
        assert!(refusal.contains(EVERYONE), "{refusal}");
        assert!(!folder.exists());
    }

    /// The owner alone is enough: a folder that this account owns is named, though the
    /// install runs as this account.
    #[test]
    fn a_folder_that_the_callers_own_account_owns_is_named() {
        let root = Folder::new("proxenos-new-folder-owner");
        let status = Command::new("icacls")
            .arg(&root.0)
            .args(["/setowner", &format!("*{}", account())])
            .status()
            .expect("INSTRUMENT: icacls runs");
        assert!(status.success(), "INSTRUMENT: icacls /setowner");
        let others = (NewFolder::for_install(&root.0).others)(&root.0).unwrap();
        let owned = format!("  {}: it is owned by ", root.0.display());
        let owner = others.first().expect("somebody is named");
        assert!(owner.starts_with(&owned), "{others:?}");
        assert!(owner.contains(&account()), "{others:?}");
    }

    /// The other side: the install's look names nobody at a folder that only Windows'
    /// own accounts can change. Nothing this test makes could show that.
    #[test]
    fn a_folder_that_only_windows_can_change_passes_the_installs_look() {
        let folder = proxenos_ipc::system_dir().unwrap();
        let others = (NewFolder::for_install(&folder).others)(&folder).unwrap();
        assert!(others.is_empty(), "{others:?}");
    }

    /// A look that fails is no yes: the new folder is deleted again, nothing is
    /// installed, and the reason is kept.
    #[test]
    fn a_new_folder_that_cannot_be_looked_at_is_deleted_again() {
        let (_downloads, source) = download("proxenos-new-folder-unread-source");
        let root = Folder::new("proxenos-new-folder-unread");
        let folder = root.0.join("Proxenos");
        let install = NewFolder {
            path: &folder,
            others: &|_| anyhow::bail!("the look failed"),
        };
        let failure = prepare_in(&source, install, |_| Ok(()))
            .expect_err("no look, no service")
            .to_string();
        assert_eq!(
            failure,
            "Nothing was installed, and the new folder is gone again. The reason: the look failed."
        );
        assert!(!folder.exists());
    }

    /// Only an empty folder is deleted. One that somebody has put something into
    /// meanwhile stays as it is, and the refusal says so.
    #[test]
    fn a_new_folder_that_holds_something_is_not_deleted() {
        let (_downloads, source) = download("proxenos-new-folder-kept-source");
        let root = Folder::new("proxenos-new-folder-kept");
        let folder = root.0.join("Proxenos");
        let install = NewFolder {
            path: &folder,
            others: &|new| {
                std::fs::write(new.join("theirs"), b"not ours").unwrap();
                Ok(vec!["  a line".to_owned()])
            },
        };
        let refusal = prepare_in(&source, install, |_| Ok(()))
            .expect_err("refused")
            .to_string();
        let first = format!(
            "another account may be able to change {}:\n  a line\nNothing was installed. Delete \
             the new folder by hand: ",
            folder.display()
        );
        assert!(refusal.starts_with(&first), "{refusal}");
        assert!(refusal.ends_with(ADVICE), "{refusal}");
        assert_eq!(std::fs::read(folder.join("theirs")).unwrap(), b"not ours");
        assert!(!folder.join(INSTALLED_EXE).exists());
    }

    /// The real install, under a test name and a test folder in Program
    /// Files: the service manager holds the copy's path, and both the copy
    /// and its folder belong to an administrator account and let in only the
    /// principals Program Files hands down. The access lists are printed too:
    /// the SIDs do not say that Users may only read. The service is never
    /// started, and vmcompute's start type is not touched.
    #[test]
    #[ignore = "needs an elevated token on a Windows host, and a build folder that no other account can change (owed release-readiness/t9/20)"]
    fn an_installed_service_runs_a_copy_in_program_files() {
        const NAME: &str = "proxenos-hcs-helper-test-t9-20";
        let folder = Folder(
            proxenos_hcs::program_files_dir()
                .unwrap()
                .join("Proxenos-test-t9-20"),
        );
        assert!(!folder.0.exists(), "INSTRUMENT: a previous run's folder");
        let installed = install_service_in(NAME, &folder.0, "S-1-5-18", "LocalSystem", None);
        let registered =
            ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
                .and_then(|manager| manager.open_service(NAME, ServiceAccess::QUERY_CONFIG))
                .and_then(|service| service.query_config());
        // Before anything is unwrapped or asserted, so that a failure, the
        // install's own included, leaves no service behind.
        let removed = uninstall_service_named(NAME);
        let installed = installed.expect("installed");
        removed.expect("the test service is removed");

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

    /// Owed release-readiness/t9/156: every Windows program the helper starts is
    /// named by its full path in the system folder. A bare name is looked for
    /// beside this exe first.
    #[test]
    fn windows_programs_are_started_from_the_system_folder() {
        let system = proxenos_ipc::system_dir().unwrap();
        for (command, exe) in [
            (vmcompute_autostart_command(), "sc.exe"),
            (
                create_daemon_task_command(Path::new("proxd.exe")),
                "schtasks.exe",
            ),
            (delete_daemon_task_command(), "schtasks.exe"),
        ] {
            let command = command.unwrap();
            let program = Path::new(command.get_program());
            assert_eq!(program, system.join(exe));
            assert!(program.is_file(), "{program:?}");
        }
    }

    fn account() -> String {
        proxenos_hcs::current_user_sid().unwrap()
    }

    /// `<root>\above\own\proxd.exe`, a file.
    fn a_program(root: &Folder) -> PathBuf {
        let own = root.0.join("above").join("own");
        std::fs::create_dir_all(&own).unwrap();
        let proxd = own.join("proxd.exe");
        std::fs::write(&proxd, b"proxd").unwrap();
        proxd
    }

    /// A junction: it needs no privilege, as a symbolic link does.
    fn mklink_junction(link: &Path, to: &Path) {
        let status = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([link, to])
            .status()
            .expect("INSTRUMENT: cmd runs");
        assert!(status.success(), "INSTRUMENT: mklink /J");
    }

    /// Owed release-readiness/t9/156: no logon task for a `proxd.exe` that
    /// Everyone may change, whose folder they may change, or a folder above it.
    /// The refusal names the place and the SID. The temp folder may itself let
    /// others in, so what is looked for is the line of the place opened here,
    /// and that Everyone is named nowhere else.
    #[test]
    fn a_proxd_that_another_account_can_change_gets_no_logon_task() {
        for (case, up) in [("file", 0), ("folder", 1), ("above", 2)] {
            let root = Folder::new(&format!("proxenos-t9-156-task-{case}"));
            let proxd = resolve_program(&a_program(&root)).unwrap();
            let opened = proxd.ancestors().nth(up).unwrap();
            open_to_everyone(opened);
            let refusal = daemon_task(proxd.to_str(), &account())
                .expect_err(case)
                .to_string();
            assert_only_names_everyone_at(&refusal, opened);
        }
    }

    /// `refusal` names Everyone once, and at `place`.
    #[track_caller]
    fn assert_only_names_everyone_at(refusal: &str, place: &Path) {
        let named: Vec<&str> = refusal
            .lines()
            .filter(|line| line.contains(EVERYONE))
            .collect();
        let place = format!("  {}: ", resolve_program(place).unwrap().display());
        assert!(
            matches!(named[..], [line] if line.starts_with(&place)),
            "{place:?} in {refusal}"
        );
    }

    /// The other side: one of Windows' own programs passes the whole walk, from
    /// the drive's root down. Nothing this test makes could show that, because
    /// the temp folder's access list is the machine's.
    #[test]
    fn a_program_that_only_windows_can_change_gets_a_logon_task() {
        let program = proxenos_ipc::system_dir().unwrap().join("schtasks.exe");
        let (registered, command) = daemon_task(program.to_str(), &account()).unwrap();
        assert_eq!(registered, resolve_program(&program).unwrap());
        let quoted = format!("\"{}\"", registered.display());
        assert!(
            command.get_args().any(|arg| arg == quoted.as_str()),
            "{command:?}"
        );
    }

    /// The advice to name a program by its own path is not given when that path is
    /// refused as well, but the path as given is named. Here the two differ only in
    /// the letters' case.
    #[test]
    fn a_program_that_is_refused_by_its_own_path_gets_no_advice_to_use_it() {
        let root = Folder::new("proxenos-t9-156-advice");
        let proxd = resolve_program(&a_program(&root)).unwrap();
        open_to_everyone(&proxd);
        let given = proxd.to_str().unwrap().to_uppercase();
        assert_ne!(Path::new(&given), proxd, "INSTRUMENT: another spelling");
        let refusal = format!(
            "{:#}",
            daemon_task(Some(&given), &account()).expect_err("refused")
        );
        let own = proxd.display();
        let both = format!(
            "{given} leads to {own}: another account may be able to change what runs from {own}:"
        );
        assert!(refusal.starts_with(&both), "{refusal}");
    }

    /// The root is a step of its own, unless the program lies in it.
    #[test]
    fn a_drives_root_above_the_programs_folder_is_told_apart() {
        use ProgramStep::{Directory, DirectoryAbove, Program, Root};
        let steps = |program: &'static str| program_steps(Path::new(program));
        assert_eq!(
            steps(r"D:\above\own\proxd.exe"),
            [
                (Path::new(r"D:\"), Root),
                (Path::new(r"D:\above"), DirectoryAbove),
                (Path::new(r"D:\above\own"), Directory),
                (Path::new(r"D:\above\own\proxd.exe"), Program),
            ]
        );
        assert_eq!(
            steps(r"D:\proxd.exe"),
            [
                (Path::new(r"D:\"), Directory),
                (Path::new(r"D:\proxd.exe"), Program),
            ]
        );
    }

    /// A program that a link leads to gets no service and no logon task, whoever
    /// can change the link. The refusal names the link and the program's own path.
    /// The program is one of Windows' own, which passes by its own path: the temp
    /// folder's access list is the machine's.
    #[test]
    fn a_program_that_a_link_leads_to_is_refused() {
        let root = Folder::new("proxenos-t9-156-followed");
        let program = proxenos_ipc::system_dir().unwrap().join("schtasks.exe");
        let link = root.0.join("link");
        mklink_junction(&link, program.parent().unwrap());
        let given = link.join("schtasks.exe");
        let expected = format!(
            "{} leads to {}. If that is the program you mean, start it or name it by that path: \
             read who can change {}: it is a link",
            given.display(),
            resolve_program(&program).unwrap().display(),
            link.display()
        );

        let folder = root.0.join("Proxenos");
        let no_service = prepare_judged(&given, &folder, |path| {
            refuse_if_others_can_change(path, &account())
        })
        .expect_err("no service");
        assert_eq!(format!("{no_service:#}"), expected);
        assert!(!folder.exists());
        let no_task = daemon_task(given.to_str(), &account()).expect_err("no task");
        assert_eq!(format!("{no_task:#}"), expected);
    }

    /// A link that led to a prepared file, and that a real folder replaced before
    /// anything was looked at: both paths pass, but the open file is not the one
    /// that was named.
    #[test]
    fn a_link_that_a_folder_replaced_is_refused() {
        let root = Folder::new("proxenos-t9-156-replaced");
        let prepared = a_program(&root);
        let link = root.0.join("link");
        mklink_junction(&link, prepared.parent().unwrap());
        let given = link.join("proxd.exe");
        let folder = root.0.join("Proxenos");
        let mut looks = 0;
        let refusal = prepare_judged(&given, &folder, |_| {
            if looks == 0 {
                std::fs::remove_dir(&link).unwrap();
                std::fs::create_dir(&link).unwrap();
                std::fs::write(&given, b"the helper").unwrap();
            }
            looks += 1;
            Ok(())
        })
        .expect_err("refused")
        .to_string();
        assert_eq!(looks, 2, "both paths are looked at");
        assert!(
            refusal.contains("was swapped while this command ran"),
            "{refusal}"
        );
        assert!(!folder.exists());
    }

    /// Such a name is refused on the path as it was given too. The program's own
    /// path has none when the name is a link's.
    #[test]
    fn a_given_path_with_a_name_that_windows_trims_is_refused() {
        let resolved = Path::new(r"C:\own\proxd.exe");
        for given in [r"C:\link \proxd.exe", r"\\?\C:\link.\proxd.exe"] {
            let refusal = judge_program(Path::new(given), resolved, |path| {
                assert_eq!(path, resolved, "the given path was looked at");
                Ok(())
            })
            .expect_err(given);
            assert_eq!(
                format!("{refusal:#}"),
                format!(
                    "{given} leads to {}. If that is the program you mean, start it or name it \
                     by that path: a name on it ends in a dot or a space",
                    resolved.display()
                )
            );
        }
    }

    /// What `install_service` rests on: a program that was started through a link
    /// is told the path with the link on it. This test starts itself that way, and
    /// the second run writes down what it was told.
    #[test]
    fn a_program_started_through_a_link_sees_the_link() {
        const REPORT_TO: &str = "PROXENOS_TEST_REPORT_EXE_TO";
        let exe = std::env::current_exe().unwrap();
        if let Some(report) = std::env::var_os(REPORT_TO) {
            std::fs::write(report, exe.to_str().unwrap()).unwrap();
            return;
        }
        let root = Folder::new("proxenos-t9-156-started");
        let link = root.0.join("link");
        mklink_junction(&link, exe.parent().unwrap());
        let through = link.join(exe.file_name().unwrap());
        let report = root.0.join("report");
        let status = Command::new(&through)
            .args([
                "--exact",
                "service::tests::a_program_started_through_a_link_sees_the_link",
            ])
            .env(REPORT_TO, &report)
            .status()
            .expect("INSTRUMENT: the second run starts");
        assert!(status.success(), "INSTRUMENT: the second run passes");
        let told = std::fs::read_to_string(&report).expect("INSTRUMENT: the second run reports");
        assert_eq!(Path::new(&told), through);
    }

    /// Absolute, and in the form that other programs read.
    #[test]
    fn a_program_is_resolved_to_its_full_path() {
        let root = Folder::new("proxenos-t9-156-resolve");
        let real = resolve_program(&a_program(&root)).unwrap();
        assert!(real.is_absolute(), "{real:?}");
        assert!(!real.to_string_lossy().contains('?'), "{real:?}");
        // Relative to this crate's folder, where the test runs.
        assert_eq!(
            resolve_program(Path::new("Cargo.toml")).unwrap(),
            resolve_program(&std::env::current_dir().unwrap().join("Cargo.toml")).unwrap()
        );
    }

    /// A link that somebody puts on the path after it was resolved is refused,
    /// wherever it leads: who made it could point it elsewhere later.
    #[test]
    fn a_link_put_on_the_path_later_is_refused() {
        let root = Folder::new("proxenos-t9-156-link");
        let proxd = a_program(&root);
        let link = resolve_program(&root.0).unwrap().join("link");
        mklink_junction(&link, proxd.parent().unwrap());
        let program = link.join("proxd.exe");
        let refusal = refuse_if_others_can_change(&program, &account()).expect_err("refused");
        assert_eq!(
            format!("{refusal:#}"),
            format!("read who can change {}: it is a link", link.display())
        );
    }

    /// Windows drops a space at the end of a path, so a folder named `own ` would
    /// be looked at as `own`, while the program in it runs from `own `.
    #[test]
    fn a_program_in_a_folder_whose_name_ends_in_a_space_is_refused() {
        let root = Folder::new("proxenos-t9-156-space");
        // Only a `\\?\` path can make such a folder.
        let own = root.0.canonicalize().unwrap().join("own ");
        std::fs::create_dir(&own).unwrap();
        std::fs::write(own.join("proxd.exe"), b"proxd").unwrap();
        let program = root.0.join("own ").join("proxd.exe");
        assert!(
            program.is_file(),
            "INSTRUMENT: the program is found without the prefix"
        );
        let refusal = resolve_program(&program).expect_err("refused").to_string();
        assert!(refusal.contains("ends in a dot or a space"), "{refusal}");
    }

    #[test]
    fn only_a_path_on_a_drive_is_kept() {
        for (resolved, full) in [
            (r"\\?\C:\own\proxd.exe", Some(r"C:\own\proxd.exe")),
            (r"\\?\C:\", Some(r"C:\")),
            (r"\\?\UNC\server\share\proxd.exe", None),
            (r"\\server\share\proxd.exe", None),
            (r"\\?\Volume\proxd.exe", None),
            (r"own\proxd.exe", None),
        ] {
            assert_eq!(
                on_a_drive(Path::new(resolved)).as_deref(),
                full.map(Path::new),
                "{resolved}"
            );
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
