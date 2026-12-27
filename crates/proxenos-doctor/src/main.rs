// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxenos-doctor` — host diagnostics (keyring + virtualization).
//!
//! Standalone CLI that wraps [`KeyringBackend`] so the user can
//! verify keychain availability and wipe test cruft without standing
//! up the full daemon. From milestone 3.8 onward the daemon's startup
//! `Broker::doctor()` invokes the same probe code path; this CLI
//! gives a way to run the probe by hand.
//!
//! v1.0/phase-12 M12.5b adds a `virtualization` subcommand that reports
//! whether this host can run the native-Windows HCS sandbox tier (the
//! `vmcompute` Host Compute Service + the HCS components). It gates on
//! *capability*, not Windows edition — the 0013 spike proved HCS boots a
//! Linux UVM on Windows Home — and is a no-op "not applicable" elsewhere.

#![deny(missing_docs)]
#![deny(missing_debug_implementations)]

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use proxenos_credentials::backend::{
    KeyringBackend, PRODUCTION_SERVICE, StorageBackend, TEST_SERVICE,
};
use proxenos_credentials::{BackendError, Secret};
use uuid::Uuid;

// The daemon's own host checks and their wording, compiled in via `#[path]`
// so the two binaries cannot drift; this one stays backend-crate-free. Not a doc
// comment: rustdoc would then look for the file's own links in this module.
#[cfg(target_os = "linux")]
#[path = "../../proxenos-sandbox/src/backend/host_posture.rs"]
#[allow(dead_code)] // the create gate's half is unused here
mod host_posture;

/// Account-name suffixes the `keyring_smoke` `#[ignore]`-gated tests
/// touch. Kept in lockstep with `proxenos-credentials/tests/
/// keyring_smoke.rs::SMOKE_ACCOUNTS`. The cleanup sweep uses this
/// list because the keyring crate's v3 API does not expose an
/// enumeration primitive — we know what we wrote, and we wipe what
/// we know.
///
/// If the smoke tests grow new accounts, add their suffixes here too.
const SMOKE_ACCOUNTS: &[&str] = &[
    "smoke-roundtrip",
    "smoke-overwrite",
    "smoke-binary",
    "smoke-delete-idempotent",
    "smoke-rotate",
];

/// Top-level CLI for the doctor.
#[derive(Debug, Parser)]
#[command(version, about = "Proxenos host diagnostics (keyring + Windows virtualization)", long_about = None)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

/// Subcommands the doctor accepts.
#[derive(Debug, Subcommand)]
enum Command {
    /// Run a synthetic put/get/delete against the configured backend
    /// and report success or failure. Intended as a pre-flight check
    /// before starting the daemon (the daemon's `Broker::doctor()`
    /// runs the same logic in 3.8+).
    Probe {
        /// Service name to probe under. Defaults to the production
        /// `"proxenos"` namespace.
        #[arg(long, default_value = PRODUCTION_SERVICE)]
        service: String,
    },
    /// Wipe entries left by the `#[ignore]`-gated smoke tests.
    /// Operates only on the `"proxenos-test"` service name; the
    /// production `"proxenos"` namespace is never touched here.
    /// Always succeeds (idempotent: missing entries are silently
    /// skipped).
    CleanTest,
    /// Report whether this host can run the native-Windows HCS sandbox
    /// tier (v1.0/phase-12). Checks the `vmcompute` (Hyper-V Host
    /// Compute Service) state + the HCS components in System32, and
    /// reports the elevation / Hyper-V-Administrators posture. Gates on
    /// **capability, not Windows edition** (HCS runs on Windows Home).
    /// Windows-only: on other hosts it reports "not applicable" and
    /// succeeds. On Linux it probes the Firecracker micro-VM tier instead
    /// (`/dev/kvm` + the pinned `firecracker`, resolved the way the daemon
    /// resolves it, including `<state_dir>/config.toml`).
    Virtualization {
        /// The daemon's state directory (Linux only): its `config.toml` may set
        /// `firecracker_binary`, and its path must be short enough for a
        /// micro-VM's sockets. Default: the daemon's default state dir. For a
        /// proxd started with `--state-dir`, pass the same one; a selfhost
        /// seat's is `~/.proxenos/selfhost/state`.
        #[arg(long)]
        state_dir: Option<std::path::PathBuf>,
    },
}

/// Not `#[tokio::main]` itself: that builds the runtime before `main`'s first line.
fn main() -> Result<()> {
    // First: before anything loads a DLL by its name (owed release-readiness/t9/168).
    #[cfg(windows)]
    proxenos_ipc::load_dlls_from_system_dir_only()
        .context("limit DLL loading to the Windows system folder")?;
    run()
}

#[tokio::main]
async fn run() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();
    match args.command {
        Command::Probe { service } => probe(&service).await,
        Command::CleanTest => clean_test().await,
        // Synchronous, read-only shell-outs — no need for the async runtime.
        Command::Virtualization { state_dir } => virtualization(state_dir),
    }
}

async fn probe(service: &str) -> Result<()> {
    let backend = KeyringBackend::with_service(service.to_string());
    // Use a fresh UUID so we never collide with a real entry.
    let probe_id = format!("doctor-probe-{}", Uuid::new_v4());
    let payload = b"proxenos-doctor-probe-payload";

    let put_result = backend.put(&probe_id, &Secret::new(payload.to_vec())).await;
    let stored = match put_result {
        Ok(s) => s,
        Err(BackendError::PermissionDenied) => {
            eprintln!(
                "FAIL: backend refused write under service `{service}`. \
                 macOS: keychain may be locked. \
                 Linux/WSL: Secret Service may not be running."
            );
            std::process::exit(1);
        }
        Err(BackendError::Unavailable(msg)) => {
            eprintln!(
                "FAIL: backend unavailable under service `{service}`: {msg}. \
                 Linux/WSL: confirm a Secret Service implementation is reachable \
                 (org.freedesktop.secrets on the session bus). \
                 macOS: confirm the login keychain is unlocked."
            );
            std::process::exit(1);
        }
        Err(other) => {
            eprintln!("FAIL: put errored under service `{service}`: {other}");
            std::process::exit(1);
        }
    };

    let got = backend
        .get(&stored)
        .await
        .context("get after successful put")?;
    if got.as_bytes() != payload {
        eprintln!(
            "FAIL: get returned {} bytes; expected {} bytes — backend round-trip is wrong",
            got.as_bytes().len(),
            payload.len()
        );
        // Best-effort cleanup before exiting so we don't leave probe cruft.
        let _ = backend.delete(&stored).await;
        std::process::exit(1);
    }

    backend
        .delete(&stored)
        .await
        .context("delete after probe")?;

    println!(
        "OK: keyring backend round-trip succeeded under service `{service}` \
         ({} bytes round-tripped, probe entry deleted).",
        payload.len()
    );
    Ok(())
}

async fn clean_test() -> Result<()> {
    let backend = KeyringBackend::with_service(TEST_SERVICE.to_string());
    let mut deleted = 0u32;
    let mut skipped = 0u32;

    for suffix in SMOKE_ACCOUNTS {
        // The smoke tests pass these suffixes verbatim into
        // `KeyringBackend::put`/`delete`; the backend prepends
        // `cred-` to form the account. Use the same path.
        match backend.delete(suffix).await {
            Ok(()) => {
                // Idempotent delete: we don't know whether anything
                // was actually present. Probe with `get` first to
                // distinguish — this also handles the "user manually
                // cleaned up" case gracefully.
                deleted += 1;
                println!(
                    "removed cred-{suffix} under service `{TEST_SERVICE}` (or no entry to remove)"
                );
            }
            Err(e) => {
                eprintln!("error wiping cred-{suffix}: {e}");
                skipped += 1;
            }
        }
    }

    println!(
        "clean-test: {} swept, {} errored. Service `{TEST_SERVICE}` cleared of \
         documented smoke-test accounts. Production `{PRODUCTION_SERVICE}` \
         entries are not affected.",
        deleted, skipped
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// v1.0/phase-12 M12.5b — native-Windows HCS sandbox-tier capability probe.
//
// The native-Windows backend (`NativeWindowsVmBackend`) drives the Hyper-V
// **Host Compute Service** (HCS, the `vmcompute` service) to boot a Linux UVM —
// the AVF twin. Whether a host can run that tier is a *capability* question, not
// an *edition* one: the 0013 spike proved HCS boots a custom Linux UVM on Windows
// **Home** (`vmcompute` is present there and already backs WSL2). So this probe
// gates on the capability — the service running + the HCS components installed —
// never on `WindowsEditionId`. The full Hyper-V role (`vmms.exe`, Hyper-V Manager,
// isolated Windows containers) is a *different*, higher tier this probe does not
// require and does not check for.
//
// `proxenos-doctor` is not an allowed-`unsafe` crate, so every check shells out to
// a read-only system tool (`sc query`, `systeminfo`, `whoami /groups`) or uses
// `std::fs`; the one call that needs FFI, for the system folder, is
// `proxenos_ipc::system_dir`. The pure parsers below take the captured
// stdout, so they unit-test in the normal macOS/Linux gate; the Windows probe is
// the thin shell-out layer over them (mirrors `proxenos-hcs::service`).
// ---------------------------------------------------------------------------

/// HCS components whose presence in the Windows system folder is the practical
/// "the Host Compute Service is installed" signal (the 0013 spike's host matrix).
/// The first field is the sub-path relative to `System32` (forward slashes —
/// `Path` accepts them on Windows); the second is a human label for the report.
#[cfg_attr(not(windows), allow(dead_code))]
const HCS_BINARIES: &[(&str, &str)] = &[
    ("computecore.dll", "HCS API surface (Hcs*)"),
    ("computestorage.dll", "VHD/layer storage API"),
    ("vmwp.exe", "per-VM worker process"),
    ("drivers/winhvr.sys", "hypervisor interface driver"),
];

/// SID of the builtin **Hyper-V Administrators** group. Reported, never gated:
/// the spike chose elevation over standing membership, and production `proxd` runs
/// elevated (M12.5b), so this is operator information, not a requirement.
#[cfg_attr(not(windows), allow(dead_code))]
const SID_HYPER_V_ADMINISTRATORS: &str = "S-1-5-32-578";

/// SID of the **High** mandatory integrity level — present in a `whoami /groups`
/// listing only for an elevated token. `HcsCreateComputeSystem` wants elevation,
/// so this is the "are we elevated?" signal (reported, not gated).
#[cfg_attr(not(windows), allow(dead_code))]
const SID_HIGH_INTEGRITY: &str = "S-1-16-12288";

/// True iff an `sc query <svc>` dump shows the service in the `RUNNING` state.
/// The relevant line looks like `        STATE              : 4  RUNNING`.
#[cfg_attr(not(windows), allow(dead_code))]
fn service_is_running(sc_query_stdout: &str) -> bool {
    sc_query_stdout
        .lines()
        .filter(|line| line.trim_start().starts_with("STATE"))
        .any(|line| line.contains("RUNNING"))
}

/// True iff `whoami /groups` lists `sid` as a whitespace-delimited token. The
/// `/groups` table is space-padded, so the SID is always its own column token —
/// matching the whole token (not a substring) avoids a longer-SID false positive.
#[cfg_attr(not(windows), allow(dead_code))]
fn groups_contains_sid(whoami_groups_stdout: &str, sid: &str) -> bool {
    whoami_groups_stdout
        .split_whitespace()
        .any(|token| token == sid)
}

/// Best-effort firmware/hypervisor signal parsed from `systeminfo`. `Some(true)`
/// = a hypervisor is already loaded OR firmware virtualization is enabled;
/// `Some(false)` = systeminfo explicitly reports firmware virtualization disabled;
/// `None` = the field wasn't found. Advisory only — `vmcompute` running already
/// implies a loaded hypervisor, so this never gates.
#[cfg_attr(not(windows), allow(dead_code))]
fn hypervisor_signal(systeminfo_stdout: &str) -> Option<bool> {
    if systeminfo_stdout.contains("A hypervisor has been detected") {
        return Some(true);
    }
    for line in systeminfo_stdout.lines() {
        if line.contains("Virtualization Enabled In Firmware") {
            if line.contains("Yes") {
                return Some(true);
            }
            if line.contains("No") {
                return Some(false);
            }
        }
    }
    None
}

/// Report whether the host can run a separate-kernel sandbox tier. On Windows this
/// probes the HCS tier (v1.0/phase-12); on Linux it probes the Firecracker micro-VM
/// tier (byzantion/8.1, ADR 0023); on macOS the tier is AVF and always present when
/// the daemon runs, so there is nothing to probe.
fn virtualization(state_dir: Option<std::path::PathBuf>) -> Result<()> {
    #[cfg(windows)]
    {
        let _ = state_dir;
        virtualization_windows()
    }
    #[cfg(target_os = "linux")]
    {
        virtualization_linux(state_dir)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = state_dir;
        println!(
            "OK: (not applicable — this host's sandbox tier is Apple Virtualization \
             Framework, always available to the daemon; there is nothing to probe)."
        );
        Ok(())
    }
}

/// The Firecracker version rule (the pinned line, its patch floor and the
/// pure check), compiled in from the daemon's own source via `#[path]` so
/// the doctor and the startup probe run ONE function (rr-fc-version-floor-6,
/// the `host_posture.rs` precedent; this binary stays
/// backend-crate-free).
#[cfg(target_os = "linux")]
#[path = "../../proxenos-sandbox/src/backend/firecracker_version.rs"]
mod firecracker_version;
#[cfg(target_os = "linux")]
use firecracker_version::{
    FIRECRACKER_MIN_PATCH, FIRECRACKER_PINNED_VERSION_LINE, version_line_matches_pin,
};

/// The refusal of a `firecracker` whose `--version` line is `first`.
#[cfg(target_os = "linux")]
fn version_refusal(binary: &str, first: &str) -> String {
    format!(
        "firecracker at `{binary}` reports {first:?}, but the micro-VM tier requires \
         {FIRECRACKER_PINNED_VERSION_LINE}{FIRECRACKER_MIN_PATCH} or a later \
         {FIRECRACKER_PINNED_VERSION_LINE}x, the one release line that this \
         build supports — {FIRECRACKER_BINARY_REMEDY}"
    )
}

/// The path of `firecracker` for a line of this report, unless it would show a
/// key of proxd's local model port that was pasted into the setting.
#[cfg(target_os = "linux")]
fn shown_binary(binary: &std::path::Path) -> String {
    let path = binary.display().to_string();
    if proxenos_ipc::shows_a_key(&path) {
        return "the path is left out, it would show a key".to_string();
    }
    path
}

/// The remedy for a missing or wrong `firecracker` binary. A LOCKSTEP COPY of
/// `proxenos_sandbox::backend::firecracker::FIRECRACKER_BINARY_REMEDY`, the
/// text the daemon logs and refuses with (`future/0185`); the test
/// `tier_texts_are_the_daemons` fails if the two drift.
#[cfg(target_os = "linux")]
const FIRECRACKER_BINARY_REMEDY: &str = "a Linux proxd bundle ships the pinned VMM beside \
     proxd, so unset a PROXENOS_FIRECRACKER_BINARY or config.toml `firecracker_binary` \
     override that points elsewhere; a source checkout fetches the pinned VMM with \
     assets/firecracker-vmm/fetch.sh and points that override at it";

/// Why the tier is absent on a host without `/dev/kvm`: a LOCKSTEP COPY of
/// `proxenos_sandbox::backend::firecracker::KVM_MISSING_REASON`.
#[cfg(target_os = "linux")]
const KVM_MISSING_REASON: &str = "/dev/kvm does not exist on this host (the kernel \
     exposes no hardware virtualization: the kvm module is not loaded, virtualization is \
     off in firmware, or this is a VM without nested virtualization); on Linux every \
     sandbox needs it. proxd itself starts and runs without it";

/// Why there is no tier on a processor that is not x86-64, whatever else the
/// host has. A LOCKSTEP COPY of
/// `proxenos_sandbox::backend::firecracker::ARCH_REASON`.
#[cfg(target_os = "linux")]
const ARCH_REASON: &str = "Proxenos has no sandbox for Linux on ARM yet: its virtual machine \
     is built for x86-64.";

/// The VMM the daemon would spawn, in the daemon's precedence order: env
/// `PROXENOS_FIRECRACKER_BINARY` ▸ config.toml `firecracker_binary` ▸ a
/// `firecracker` beside the running executable ▸ the bare `PATH` name.
///
/// A LOCKSTEP COPY of `proxenos-daemon`'s `config::resolve_firecracker_binary`
/// (this binary is backend- and daemon-crate-free). Change the two
/// together; both carry the same precedence table test. The beside-the-
/// executable arm looks next to THIS binary, which matches the daemon's
/// answer when the doctor sits beside `proxd`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn resolve_firecracker_binary(
    env: Option<std::ffi::OsString>,
    config: Option<&str>,
    beside_exe: Option<std::path::PathBuf>,
) -> std::path::PathBuf {
    env.map(std::path::PathBuf::from)
        .or_else(|| config.map(std::path::PathBuf::from))
        .or(beside_exe)
        .unwrap_or_else(|| std::path::PathBuf::from("firecracker"))
}

/// A `firecracker` file in the running executable's directory, if one exists
/// (lockstep with the daemon's `config::firecracker_beside_exe`).
#[cfg(target_os = "linux")]
fn firecracker_beside_exe() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let candidate = exe.parent()?.join("firecracker");
    candidate.is_file().then_some(candidate)
}

/// The daemon's default state dir on Linux: `$XDG_DATA_HOME/proxenos`, else
/// `~/.local/share/proxenos`. A copy of `proxenos_store::default_state_dir`'s
/// Linux arm (the store crate is not a dependency here).
#[cfg(target_os = "linux")]
fn default_state_dir_linux() -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share"))
        })
        .map(|base| base.join("proxenos"))
}

/// `firecracker_binary` from a config.toml body. `Ok(None)` when the key is
/// absent; `Err` when the file does not parse or the key is not a string —
/// the daemon refuses to start on either, so the doctor reports it, a parse
/// error in the daemon's own form (`proxenos_ipc::config_error`).
#[cfg(target_os = "linux")]
fn firecracker_binary_from_config(body: &str) -> Result<Option<String>> {
    let table: toml::Table = toml::from_str(body)
        .map_err(|mut e: toml::de::Error| {
            e.set_input(None);
            anyhow::Error::msg(proxenos_ipc::config_error(body, e.span(), &e.to_string()))
        })
        .context("parse config.toml")?;
    match table.get("firecracker_binary") {
        None => Ok(None),
        Some(toml::Value::String(s)) => Ok(Some(s.clone())),
        Some(other) => anyhow::bail!(
            "`firecracker_binary` must be a string, found {}",
            other.type_str()
        ),
    }
}

/// The pidfd line of the micro-VM report and, for a failed check, the reason
/// the tier is absent, in the daemon's own words. Pure, so the wording is
/// testable.
#[cfg(target_os = "linux")]
fn pidfd_report(probe: Result<(), String>) -> (String, Option<String>) {
    match probe {
        Ok(()) => ("  pidfd: opens, waits and signals (OK)".to_string(), None),
        Err(detail) => (
            format!("  pidfd: NOT usable ({detail})"),
            Some(format!(
                "pidfd unavailable: {detail} ({})",
                host_posture::VMM_PIDFD_REQUIREMENT
            )),
        ),
    }
}

/// The Linux probe body (byzantion/8.1): the four checks that gate the
/// micro-VM tier — `/dev/kvm` opens read-write, the pinned `firecracker` binary
/// resolves and reports a version at or above the pinned line's floor, the
/// host allows the pidfd calls the daemon stops a VMM with, AND the state
/// directory's path is short enough for a micro-VM's sockets. On a
/// capable host it prints `OK:` and exits 0; otherwise `FAIL:` with the
/// remediation and exits 1. Self-contained (`std::fs`, a `--version`
/// shell-out and `host_posture.rs`, compiled in); no `proxenos-sandbox`
/// dependency.
#[cfg(target_os = "linux")]
fn virtualization_linux(state_dir: Option<std::path::PathBuf>) -> Result<()> {
    use std::process::Command as ProcCommand;

    println!("Linux micro-VM (Firecracker) sandbox-tier capability probe (byzantion/8.1):");
    // As in the daemon's `tier_decision`: nothing below could help.
    if !cfg!(target_arch = "x86_64") {
        anyhow::bail!("{ARCH_REASON}");
    }
    let mut failures: Vec<String> = Vec::new();

    // (1) /dev/kvm read-write — the load-bearing capability.
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/kvm")
    {
        Ok(_) => println!("  /dev/kvm: opens read-write (OK)"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            println!("  /dev/kvm: does not exist");
            failures.push(KVM_MISSING_REASON.to_string());
        }
        Err(e) => {
            println!("  /dev/kvm: NOT usable ({e})");
            failures.push(format!(
                "/dev/kvm is not openable read-write ({e}) — on distros shipping 0660 \
                 /dev/kvm, add your user to the `kvm` group (Fedora-family ships 0666, \
                 no group needed)"
            ));
        }
    }

    // (2) the pinned firecracker binary, resolved as the daemon resolves it:
    // env ▸ config.toml ▸ beside this executable ▸ PATH.
    let state_dir = state_dir.or_else(default_state_dir_linux);
    let config_value = match &state_dir {
        Some(dir) => {
            let path = dir.join("config.toml");
            match std::fs::read_to_string(&path) {
                Ok(body) => match firecracker_binary_from_config(&body) {
                    Ok(v) => v,
                    Err(e) => {
                        println!("  config.toml `{}`: NOT usable ({e:#})", path.display());
                        failures.push(format!(
                            "`{}` does not parse ({e:#}) — the daemon refuses to start on it",
                            path.display()
                        ));
                        None
                    }
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => {
                    println!("  config.toml `{}`: NOT readable ({e})", path.display());
                    failures.push(format!("`{}` is not readable ({e})", path.display()));
                    None
                }
            }
        }
        None => None,
    };
    let binary = resolve_firecracker_binary(
        std::env::var_os("PROXENOS_FIRECRACKER_BINARY"),
        config_value.as_deref(),
        firecracker_beside_exe(),
    );
    let shown = shown_binary(&binary);
    match ProcCommand::new(&binary).arg("--version").output() {
        Ok(out) => {
            let first = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or_default()
                .to_string();
            if version_line_matches_pin(&first).is_ok() {
                println!("  firecracker `{shown}`: {first} (OK)");
            } else {
                println!("  firecracker `{shown}`: {first:?} (version refused)");
                failures.push(version_refusal(&shown, &first));
            }
        }
        Err(e) => {
            println!("  firecracker `{shown}`: NOT runnable ({e})");
            failures.push(format!(
                "firecracker binary `{shown}` is not runnable ({e}) — {FIRECRACKER_BINARY_REMEDY}"
            ));
        }
    }

    // (3) the pidfd calls, through the daemon's own probe.
    let (line, failure) = pidfd_report(host_posture::probe::vmm_pidfd());
    println!("{line}");
    failures.extend(failure);

    // (4) the state directory's length, through the daemon's own check. With no
    // directory known there is nothing to measure, and proxd would not start.
    let refusal = state_dir
        .as_deref()
        .map(|dir| host_posture::micro_vm_socket_refusal(dir, &uuid::Uuid::nil().to_string()));
    println!(
        "  state directory: {}",
        match &refusal {
            None => "not known, so the length of its path is not checked",
            Some(None) => "its path is short enough for a micro-VM's sockets (OK)",
            Some(Some(_)) => "NOT usable (its path is too long for a micro-VM's sockets)",
        }
    );
    failures.extend(refusal.flatten());

    // (5) Landlock — ADVISORY, deliberately not a gate. The tier runs fine
    // without it; what it gates is writable host `Bind` shares, which the
    // daemon refuses at create on a host that cannot arm a ruleset (the 9p
    // share server's per-thread landlock confines every open it makes,
    // ADR 0026). So a landlock-less host loses one feature,
    // not the tier, and reporting it as a tier failure would be wrong.
    let armed = landlock_can_be_armed();
    println!(
        "  landlock: {}",
        if armed {
            "a ruleset arms (OK — writable host Bind shares available)"
        } else {
            "CANNOT be armed (advisory — see below)"
        }
    );

    if failures.is_empty() {
        println!("OK: the Linux micro-VM (Firecracker) sandbox tier is available on this host.");
        // The remaining prerequisite, the guest image, is embedded in proxd and
        // this binary cannot see it (`future/0185`); say so rather than imply it.
        println!(
            "  (the guest image is embedded in proxd, which this probe cannot read; proxd's \
             startup log names it if it is missing)"
        );
        if let Some(advisory) = landlock_share_advisory(armed) {
            println!("{advisory}");
        }
        Ok(())
    } else {
        println!("FAIL: the micro-VM tier is NOT available:");
        for f in &failures {
            println!("  - {f}");
        }
        if let Some(advisory) = landlock_share_advisory(armed) {
            println!("{advisory}");
        }
        anyhow::bail!(
            "micro-VM tier prerequisites unmet ({} issue(s))",
            failures.len()
        )
    }
}

/// Can this host arm a Landlock ruleset?
///
/// The SAME build `proxenos_sandbox::backend::kernel_features::
/// probe_landlock_support` runs: `host_posture::probe::landlock_v1_armed`,
/// compiled into this binary via a `#[path]` include (this binary
/// stays backend-crate-free, the Windows-arm precedent), so the two answers
/// cannot drift.
///
/// ABI **v1** (kernel 5.13) is the floor, not v2: the 9p share server's
/// confinement rests entirely on the v1 access bits. `HardRequirement` is
/// what makes this a probe rather than a best-effort build — a compat
/// downgrade becomes an `Err` instead of a silently narrower ruleset. It
/// stops at `create()` on purpose: `restrict_self()` would need
/// `PR_SET_NO_NEW_PRIVS`, which a diagnostic must not set on itself.
///
/// NOT a kernel-version read. `/proc/sys/kernel/osrelease` says nothing
/// about whether the LSM is compiled in, present in the boot `lsm=` list,
/// or reachable through an outer sandbox's seccomp filter — and a version
/// parse standing in for this question is exactly the defect this check
/// exists to surface (repo-correctness M1/R1).
#[cfg(target_os = "linux")]
fn landlock_can_be_armed() -> bool {
    host_posture::probe::landlock_v1_armed()
}

/// The operator-facing advisory for a host that cannot arm Landlock.
/// `None` when it can. Pure, so the WORDING is testable — the point of the
/// check is that an operator who hits the create-time refusal can find out
/// why, so the text has to name the condition, the scope, and the remedy.
#[cfg(target_os = "linux")]
fn landlock_share_advisory(armed: bool) -> Option<String> {
    if armed {
        return None;
    }
    Some(
        "ADVISORY: Landlock cannot be armed on this host, so WRITABLE host Bind \
         shares are refused at sandbox-create on the micro-VM tier.\n  \
         Why: the 9p share server's per-thread Landlock restriction is what \
         keeps the files it opens inside the shared folder (ADR 0026), so \
         serving a share here would give a guest daemon-euid filesystem \
         reach. It is refused rather than served unconfined.\n  \
         Scope: per writable Bind, NOT per sandbox. Everything else on the \
         micro-VM tier still works.\n  \
         Causes: the Landlock LSM is compiled out of the running kernel \
         (CONFIG_SECURITY_LANDLOCK), absent from the boot `lsm=` list, or \
         blocked by an outer sandbox's seccomp filter (running proxd inside a \
         container is the common one).\n  \
         Remedy: add `landlock` to the kernel `lsm=` boot parameter, or run the \
         daemon outside the confining container. Kernel 5.13+ is enough — ABI v1 \
         is the floor."
            .to_string(),
    )
}

/// The Windows probe body: the capability checks that form the gate (1 + 2) plus
/// the advisory hypervisor signal (3) and the elevation posture (4). Shells out to
/// read-only tools and uses `std::fs`; the `unsafe` FFI that names the system
/// folder is in `proxenos-ipc`.
///
/// VERIFY ON WINDOWS: this arm cannot run in the macOS/Linux gate; exercise it on
/// the Windows fleet box (Mjolnir). On a capable host `proxenos-doctor
/// virtualization` prints `OK:` and exits 0; on a virtualization-disabled host it
/// prints `FAIL:` with the remediation hint and exits 1.
#[cfg(windows)]
fn virtualization_windows() -> Result<()> {
    use std::process::Command as ProcCommand;

    // Asked of Windows: for a bare program name Rust looks beside this exe first,
    // and an account can set `SystemRoot` for itself (owed release-readiness/t9/168).
    let system32 = proxenos_ipc::system_dir().context("find the Windows system folder")?;

    println!("Native-Windows HCS sandbox-tier capability probe (v1.0/phase-12):");

    // Capability failures that gate the tier; the posture lines below never add here.
    let mut failures: Vec<String> = Vec::new();

    // (1) vmcompute — the load-bearing capability (HCS is what the backend drives).
    let vmcompute_running = match ProcCommand::new(system32.join("sc.exe"))
        .args(["query", "vmcompute"])
        .output()
    {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let running = service_is_running(&stdout);
            if running {
                println!("  vmcompute (Hyper-V Host Compute Service): RUNNING");
            } else if out.status.success() {
                println!("  vmcompute (Hyper-V Host Compute Service): present but NOT running");
            } else {
                println!("  vmcompute (Hyper-V Host Compute Service): not installed");
            }
            running
        }
        Err(e) => {
            println!("  vmcompute: could not query (`sc query vmcompute` failed: {e})");
            false
        }
    };
    if !vmcompute_running {
        failures.push("the `vmcompute` (Hyper-V Host Compute Service) is not running".to_string());
    }

    // (2) HCS components in the Windows system folder (std::fs — no FFI).
    for (rel, label) in HCS_BINARIES {
        let path = system32.join(rel);
        if path.is_file() {
            println!("  {rel} ({label}): present");
        } else {
            println!("  {rel} ({label}): MISSING");
            failures.push(format!("{rel} is absent from {}", system32.display()));
        }
    }

    // (3) Hypervisor / firmware virtualization — advisory (vmcompute running
    //     already implies a loaded hypervisor; this is a friendly cross-check).
    match ProcCommand::new(system32.join("systeminfo.exe")).output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            match hypervisor_signal(&stdout) {
                Some(true) => {
                    println!("  hypervisor / firmware virtualization: present (advisory)")
                }
                Some(false) => println!(
                    "  hypervisor / firmware virtualization: firmware reports DISABLED (advisory)"
                ),
                None => {
                    println!("  hypervisor / firmware virtualization: indeterminate (advisory)")
                }
            }
        }
        Err(e) => println!(
            "  hypervisor / firmware virtualization: could not query systeminfo ({e}) (advisory)"
        ),
    }

    // (4) Elevation / Hyper-V-Administrators posture — informational, never gates.
    match ProcCommand::new(system32.join("whoami.exe"))
        .arg("/groups")
        .output()
    {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let elevated = groups_contains_sid(&stdout, SID_HIGH_INTEGRITY);
            let hyperv_admin = groups_contains_sid(&stdout, SID_HYPER_V_ADMINISTRATORS);
            println!(
                "  token: {}; Hyper-V Administrators ({SID_HYPER_V_ADMINISTRATORS}): {}",
                if elevated {
                    "HIGH integrity (elevated)"
                } else {
                    "not elevated (UAC-filtered)"
                },
                if hyperv_admin {
                    "member"
                } else {
                    "not a member"
                },
            );
            if !elevated {
                println!(
                    "  note: HcsCreateComputeSystem requires an elevated token; production \
                     proxd runs as an elevated service / elevation-requesting app (M12.5b), \
                     so this posture is informational, not a failure."
                );
            }
        }
        Err(e) => println!("  token posture: could not query `whoami /groups` ({e})"),
    }

    // Gate on CAPABILITY (vmcompute running + HCS components present), NOT edition.
    if failures.is_empty() {
        println!(
            "OK: native-Windows HCS sandbox tier is available (vmcompute running, HCS \
             components present). Gated on capability, not Windows edition — HCS runs on \
             Windows Home."
        );
        Ok(())
    } else {
        eprintln!(
            "FAIL: native-Windows HCS sandbox tier unavailable — {}. Remediation: enable the \
             Windows 'Hyper-V Host Compute Service' (it ships on Home/Pro/etc. and also backs \
             WSL2 — `wsl --install` pulls it in) and enable virtualization (VT-x/AMD-V) in \
             firmware. This gates on capability, not Windows edition.",
            failures.join("; ")
        );
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_parses() {
        Args::command().debug_assert();
    }

    #[test]
    fn smoke_accounts_kept_in_sync() {
        // Compile-time sanity check that the list isn't accidentally
        // emptied. The lockstep is enforced by code review and by
        // adding new suffixes in both files.
        assert!(SMOKE_ACCOUNTS.len() >= 4);
        for s in SMOKE_ACCOUNTS {
            assert!(s.starts_with("smoke-"));
        }
    }

    #[test]
    fn probe_subcommand_default_service() {
        let parsed = Args::try_parse_from(["proxenos-doctor", "probe"]).unwrap();
        match parsed.command {
            Command::Probe { service } => assert_eq!(service, PRODUCTION_SERVICE),
            other => panic!("expected Probe, got {other:?}"),
        }
    }

    #[test]
    fn probe_subcommand_custom_service() {
        let parsed =
            Args::try_parse_from(["proxenos-doctor", "probe", "--service", "proxenos-test"])
                .unwrap();
        match parsed.command {
            Command::Probe { service } => assert_eq!(service, "proxenos-test"),
            other => panic!("expected Probe, got {other:?}"),
        }
    }

    #[test]
    fn clean_test_subcommand() {
        let parsed = Args::try_parse_from(["proxenos-doctor", "clean-test"]).unwrap();
        assert!(matches!(parsed.command, Command::CleanTest));
    }

    #[test]
    fn virtualization_subcommand() {
        let parsed = Args::try_parse_from(["proxenos-doctor", "virtualization"]).unwrap();
        assert!(matches!(
            parsed.command,
            Command::Virtualization { state_dir: None }
        ));
        let parsed =
            Args::try_parse_from(["proxenos-doctor", "virtualization", "--state-dir", "/s"])
                .unwrap();
        assert!(matches!(
            parsed.command,
            Command::Virtualization { state_dir: Some(ref d) } if d.as_path() == std::path::Path::new("/s")
        ));
    }

    /// The same precedence table as `proxenos-daemon`'s
    /// `firecracker_binary_precedence_table` — the two resolvers are lockstep
    /// copies, so the two tables must stay row-for-row identical.
    #[test]
    fn firecracker_binary_precedence_table() {
        struct Row {
            why: &'static str,
            env: Option<&'static str>,
            config: Option<&'static str>,
            beside: Option<&'static str>,
            want: &'static str,
        }
        const BESIDE: Option<&str> = Some("/opt/bundle/firecracker");
        let rows = [
            Row {
                why: "env wins over everything",
                env: Some("/env/fc"),
                config: Some("/cfg/fc"),
                beside: BESIDE,
                want: "/env/fc",
            },
            Row {
                why: "config wins over the bundled sibling",
                env: None,
                config: Some("/cfg/fc"),
                beside: BESIDE,
                want: "/cfg/fc",
            },
            Row {
                why: "the bundled sibling wins over PATH",
                env: None,
                config: None,
                beside: BESIDE,
                want: "/opt/bundle/firecracker",
            },
            Row {
                why: "nothing set: the bare PATH name",
                env: None,
                config: None,
                beside: None,
                want: "firecracker",
            },
            Row {
                why: "env alone",
                env: Some("/env/fc"),
                config: None,
                beside: None,
                want: "/env/fc",
            },
            Row {
                why: "config alone",
                env: None,
                config: Some("/cfg/fc"),
                beside: None,
                want: "/cfg/fc",
            },
        ];
        for r in rows {
            assert_eq!(
                resolve_firecracker_binary(
                    r.env.map(std::ffi::OsString::from),
                    r.config,
                    r.beside.map(std::path::PathBuf::from),
                ),
                std::path::PathBuf::from(r.want),
                "{}",
                r.why
            );
        }
    }

    /// The doctor reads config.toml now (it used to ignore it while its
    /// remedy text told the operator to set it).
    #[cfg(target_os = "linux")]
    #[test]
    fn config_toml_firecracker_binary_is_read() {
        assert_eq!(
            firecracker_binary_from_config("firecracker_binary = \"/opt/fc\"\n").unwrap(),
            Some("/opt/fc".to_string())
        );
        assert_eq!(
            firecracker_binary_from_config("http_listen = \"127.0.0.1:8645\"\n").unwrap(),
            None
        );
        assert!(firecracker_binary_from_config("firecracker_binary = 7\n").is_err());
        assert!(firecracker_binary_from_config("not = [toml").is_err());
        for body in ["pxk_0a0a\n", "http_listen = pxk_0a0a\n"] {
            let error = firecracker_binary_from_config(&format!("# one\n{body}")).unwrap_err();
            let shown = format!("{error:#} {error:?}");
            assert!(!shown.contains("pxk_"), "{error:#}");
            assert!(shown.contains("line 2: "), "{error:#}");
        }
        assert_eq!(shown_binary("/opt/fc".as_ref()), "/opt/fc");
        let shown = shown_binary("pxk_0a0a".as_ref());
        assert!(!shown.contains("pxk_"), "{shown}");
    }

    /// `future/0185`: the doctor and the daemon give one remedy per failure.
    /// This binary cannot import the sandbox crate, so the test reads its
    /// source and finds each copy.
    #[cfg(target_os = "linux")]
    #[test]
    fn tier_texts_are_the_daemons() {
        let source = include_str!("../../proxenos-sandbox/src/backend/firecracker.rs");
        // A `\` line end drops the newline and the next line's leading
        // whitespace, as the compiler does.
        let mut joined = String::new();
        let mut rest = source;
        while let Some(i) = rest.find("\\\n") {
            joined.push_str(&rest[..i]);
            rest = rest[i + 2..].trim_start();
        }
        joined.push_str(rest);
        for (name, text) in [
            ("FIRECRACKER_BINARY_REMEDY", FIRECRACKER_BINARY_REMEDY),
            ("KVM_MISSING_REASON", KVM_MISSING_REASON),
            ("ARCH_REASON", ARCH_REASON),
        ] {
            let decl = format!("pub const {name}: &str = \"{text}\";");
            assert!(
                joined.contains(&decl),
                "{name} drifted from the daemon's copy"
            );
        }
    }

    /// owed/release-readiness/t11/05: a failed pidfd check is a reason the
    /// tier is absent, and names the call.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_pidfd_check_reports_its_line_and_its_failure() {
        assert_eq!(
            pidfd_report(Ok(())),
            ("  pidfd: opens, waits and signals (OK)".to_string(), None)
        );
        let detail = "pidfd_send_signal: Function not implemented (os error 38)";
        assert_eq!(
            pidfd_report(Err(detail.to_string())),
            (
                format!("  pidfd: NOT usable ({detail})"),
                Some(format!(
                    "pidfd unavailable: {detail} (the micro-VM tier needs Linux 5.10 or \
                     later and a seccomp profile that allows pidfd_open, waitid and \
                     pidfd_send_signal)"
                ))
            )
        );
    }

    /// The floor's table, shared with the sandbox crate's
    /// `version_pin_accepts_the_line_and_refuses_others`, run through the
    /// `#[path]`-compiled rule as this binary builds it.
    #[cfg(target_os = "linux")]
    #[test]
    fn firecracker_version_floor_matches_the_shared_table() {
        let table = include_str!("../../../assets/firecracker-vmm/version-floor-cases.txt");
        let (mut accepted, mut refused) = (0, 0);
        for row in table
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            let (verdict, line) = row.split_once('\t').expect("`verdict<TAB>line`");
            let want = match verdict {
                "accept" => {
                    accepted += 1;
                    true
                }
                "refuse" => {
                    refused += 1;
                    false
                }
                other => panic!("unknown verdict {other:?} in {row:?}"),
            };
            assert_eq!(version_line_matches_pin(line).is_ok(), want, "{line:?}");
        }
        assert!(accepted > 0 && refused > 0, "{accepted} / {refused}");
        assert!(version_line_matches_pin("").is_err());
    }

    /// The refusal names the one line this build takes, and no fault that
    /// v1.17 and v1.18 do not carry.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_version_refusal_names_the_supported_line() {
        let text = version_refusal("firecracker", "Firecracker v1.18.0");
        assert!(
            text.contains("requires v1.19.0 or a later v1.19.x, the one release line that"),
            "{text}"
        );
        assert!(!text.contains("CVE"), "{text}");
        assert!(text.contains(FIRECRACKER_BINARY_REMEDY), "{text}");
    }

    /// Lockstep with the daemon's test of the same name: the bundled VMM's
    /// pin must sit inside this binary's copy of the probe line.
    #[cfg(target_os = "linux")]
    #[test]
    fn bundled_firecracker_pin_is_inside_the_probe_line() {
        let script = include_str!("../../../assets/firecracker-vmm/fetch.sh");
        let version = script
            .lines()
            .find_map(|l| l.strip_prefix("FC_VERSION=\""))
            .and_then(|v| v.strip_suffix('"'))
            .expect("fetch.sh pins FC_VERSION=\"vX.Y.Z\"");
        assert!(
            version_line_matches_pin(&format!("Firecracker {version}")).is_ok(),
            "fetch.sh pins {version}, which the doctor's floor refuses \
             ({FIRECRACKER_PINNED_VERSION_LINE}{FIRECRACKER_MIN_PATCH} or a later \
             {FIRECRACKER_PINNED_VERSION_LINE}x)"
        );
    }

    #[test]
    fn service_running_parses_sc_query_state() {
        let running = "\
SERVICE_NAME: vmcompute
        TYPE               : 10  WIN32_OWN_PROCESS
        STATE              : 4  RUNNING
        WIN32_EXIT_CODE    : 0  (0x0)";
        assert!(service_is_running(running));

        let stopped = "\
SERVICE_NAME: vmcompute
        TYPE               : 10  WIN32_OWN_PROCESS
        STATE              : 1  STOPPED";
        assert!(!service_is_running(stopped));

        // Absent service: `sc query` prints an error and no STATE line.
        let absent = "[SC] EnumQueryServicesStatus:OpenService FAILED 1060:";
        assert!(!service_is_running(absent));
    }

    #[test]
    fn groups_sid_matches_whole_token_only() {
        let groups = "\
GROUP INFORMATION
-----------------

Group Name                             Type             SID          Attributes
====================================== ================ ============ ==========
BUILTIN\\Hyper-V Administrators         Alias            S-1-5-32-578 Mandatory group
Mandatory Label\\High Mandatory Level   Label            S-1-16-12288";
        assert!(groups_contains_sid(groups, SID_HYPER_V_ADMINISTRATORS));
        assert!(groups_contains_sid(groups, SID_HIGH_INTEGRITY));
        // A medium-integrity (UAC-filtered) token has no High SID.
        assert!(!groups_contains_sid(groups, "S-1-16-8192"));
        // Whole-token match: a longer SID sharing the prefix must not match.
        assert!(!groups_contains_sid(
            "S-1-5-32-5780",
            SID_HYPER_V_ADMINISTRATORS
        ));
    }

    #[test]
    fn hypervisor_signal_reads_systeminfo() {
        assert_eq!(
            hypervisor_signal(
                "Hyper-V Requirements:      A hypervisor has been detected. Features required \
                 for Hyper-V will not be displayed."
            ),
            Some(true)
        );
        assert_eq!(
            hypervisor_signal("                           Virtualization Enabled In Firmware: Yes"),
            Some(true)
        );
        assert_eq!(
            hypervisor_signal("                           Virtualization Enabled In Firmware: No"),
            Some(false)
        );
        assert_eq!(
            hypervisor_signal("OS Name: Microsoft Windows 11 Home"),
            None
        );
    }

    #[test]
    fn hcs_binaries_list_is_the_spike_matrix() {
        let names: Vec<&str> = HCS_BINARIES.iter().map(|(rel, _)| *rel).collect();
        assert_eq!(
            names,
            vec![
                "computecore.dll",
                "computestorage.dll",
                "vmwp.exe",
                "drivers/winhvr.sys",
            ]
        );
    }

    /// The advisory is the ONLY place an operator learns why a writable
    /// Bind was refused, so its wording is the deliverable — pin it.
    /// Silence on a capable host matters just as much: a diagnostic that
    /// warns about landlock on every host teaches operators to ignore it.
    #[cfg(target_os = "linux")]
    #[test]
    fn landlock_advisory_names_the_condition_scope_and_remedy() {
        assert_eq!(
            landlock_share_advisory(true),
            None,
            "a host that CAN arm a ruleset must get no advisory at all"
        );
        let text = landlock_share_advisory(false).expect("a landlock-less host must be told");
        for needle in [
            // the condition, in the words the refusal uses
            "Landlock cannot be armed",
            "WRITABLE host Bind",
            "refused at sandbox-create",
            // the scope — the fix is bounded, and an operator who thinks the
            // whole tier died will revert rather than remediate
            "per writable Bind, NOT per sandbox",
            // the three real causes, none of which is a kernel version
            "compiled out",
            "lsm=",
            "seccomp",
            // the remedy, and the actual floor (v1 / 5.13, not 5.19)
            "5.13",
        ] {
            assert!(
                text.contains(needle),
                "the landlock advisory must mention {needle:?}; got:\n{text}"
            );
        }
        assert!(
            !text.contains("5.19"),
            "the advisory must NOT name 5.19 — that was the wrong predicate this \
             whole batch removes; ABI v1 (5.13) is the floor"
        );
    }

    /// The probe must run and answer without panicking on whatever host the
    /// gate is on. It cannot assert WHICH answer — that is a property of the
    /// host, and asserting it would make the test a host detector.
    #[cfg(target_os = "linux")]
    #[test]
    fn landlock_probe_answers_without_panicking() {
        let first = landlock_can_be_armed();
        assert_eq!(first, landlock_can_be_armed(), "the probe must be stable");
    }
}
