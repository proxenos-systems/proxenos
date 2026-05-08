//! Solenoid agent entrypoint: PID 1 of every native sandbox.
//!
//! Two modes (4.3 stub; 4.4 will fill in the long-lived `--daemon`
//! protocol):
//!
//! 1. `solenoid-agent-entrypoint --daemon` -- parks forever. The
//!    full impl will connect to `/run/solenoid/daemon.sock`,
//!    perform the sandbox-identity handshake (see
//!    `docs/phase-4-sandboxing-substrate.md` lines 351-356), and
//!    serve `exec` requests from the daemon over a control channel.
//! 2. `solenoid-agent-entrypoint <cmd> [args...]` -- `exec`s the
//!    requested command, replacing the entrypoint's process image.
//!    Used by the OCI spec's one-shot path that the native-Linux
//!    backend wires up in 4.4.
//!
//! Milestone 4.4b: BEFORE either dispatch, the entrypoint applies
//! a landlock ruleset derived from two env vars:
//! `SOLENOID_LANDLOCK_RO_PATHS` (colon-separated; granted
//! `Read|Execute`) and `SOLENOID_LANDLOCK_RW_PATHS` (granted
//! `from_all(V2)`). Empty / unset env => no restriction (permits
//! development workflows). Errors abort with exit 64 so the
//! supervisor can distinguish "landlock setup failed" from a
//! generic exec failure.
//!
//! Statically linked via `--target x86_64-unknown-linux-musl` plus
//! the `+crt-static` rustflag in this crate's `.cargo/config.toml`.
//! That gives us a position-independent ELF with no dynamic-linker
//! dependency, runnable inside any kernel 3.2+ regardless of host
//! libc. The `landlock` crate is pure-Rust over `libc::syscall`,
//! so adding it does not break the static-pie build.

use std::os::unix::process::CommandExt;
use std::process::Command;

fn main() {
    if let Err(e) = apply_landlock_from_env() {
        eprintln!("solenoid-agent-entrypoint: landlock setup failed: {e}");
        std::process::exit(64);
    }
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--daemon") => run_daemon(),
        Some(cmd) => run_argv(cmd, &args[2..]),
        None => {
            eprintln!(
                "usage: solenoid-agent-entrypoint --daemon\n\
                 usage: solenoid-agent-entrypoint <cmd> [args...]"
            );
            std::process::exit(2);
        }
    }
}

/// Apply the landlock ruleset derived from env vars.
///
/// Reads `SOLENOID_LANDLOCK_RO_PATHS` and
/// `SOLENOID_LANDLOCK_RW_PATHS` (each colon-separated); empty/unset
/// vars produce no restriction (permits dev paths that don't set
/// them). Both vars present and non-empty triggers a landlock
/// ruleset that grants `Read|Execute` on RO paths,
/// `from_all(V2)` on RW paths, and rejects everything else.
///
/// Verifies `PR_GET_NO_NEW_PRIVS` is set first — the kernel
/// requires NNP to call `landlock_restrict_self`, and Solenoid
/// always sets NNP via the OCI spec
/// (`crates/solenoid-sandbox/src/backend/oci_spec.rs:109`). If NNP
/// is somehow unset, abort: a libcontainer regression that
/// silently dropped NNP would catastrophically widen the sandbox
/// boundary.
fn apply_landlock_from_env() -> Result<(), String> {
    use landlock::{
        ABI, Access, AccessFs, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreatedAttr,
    };

    let ro = std::env::var("SOLENOID_LANDLOCK_RO_PATHS").unwrap_or_default();
    let rw = std::env::var("SOLENOID_LANDLOCK_RW_PATHS").unwrap_or_default();
    if ro.is_empty() && rw.is_empty() {
        // No env => caller opts out (development / non-sandboxed
        // direct runs). The seccomp profile + masked paths still
        // apply via libcontainer.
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

    let abi = ABI::V2;
    let ro_access = AccessFs::Execute | AccessFs::ReadFile | AccessFs::ReadDir;
    let rw_access = AccessFs::from_all(abi);
    let mut rs = Ruleset::default()
        .handle_access(AccessFs::from_all(abi))
        .map_err(|e| format!("handle_access: {e}"))?
        .create()
        .map_err(|e| format!("create: {e}"))?;
    for p in ro.split(':').filter(|s| !s.is_empty()) {
        rs = rs
            .add_rule(PathBeneath::new(
                PathFd::new(p).map_err(|e| format!("PathFd ro {p}: {e}"))?,
                ro_access,
            ))
            .map_err(|e| format!("add_rule ro {p}: {e}"))?;
    }
    for p in rw.split(':').filter(|s| !s.is_empty()) {
        rs = rs
            .add_rule(PathBeneath::new(
                PathFd::new(p).map_err(|e| format!("PathFd rw {p}: {e}"))?,
                rw_access,
            ))
            .map_err(|e| format!("add_rule rw {p}: {e}"))?;
    }
    rs.restrict_self()
        .map_err(|e| format!("restrict_self: {e}"))?;
    Ok(())
}

fn run_daemon() -> ! {
    // 4.3 stub. The 4.4 implementation will:
    //   - Open /run/solenoid/daemon.sock
    //   - Send a hello frame including the per-sandbox nonce supplied
    //     via the SOLENOID_SANDBOX_NONCE env var
    //   - Wait for ExecRequest frames; on each, fork a child, set up
    //     stdio pipes, exec the requested command, stream output back
    //   - On daemon disconnect, exit non-zero so the sandbox supervisor
    //     can detect a broken control channel
    eprintln!(
        "solenoid-agent-entrypoint: --daemon stub (milestone 4.3); \
         awaiting full impl in milestone 4.4"
    );
    loop {
        std::thread::park();
    }
}

fn run_argv(cmd: &str, args: &[String]) -> ! {
    // CommandExt::exec replaces the current process image; on
    // success it does not return. The Err arm fires only when
    // the requested binary cannot be loaded (ENOENT, EACCES, etc.).
    let err = Command::new(cmd).args(args).exec();
    eprintln!("solenoid-agent-entrypoint: exec {cmd}: {err}");
    std::process::exit(127);
}
