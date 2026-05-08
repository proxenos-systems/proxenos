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
//! Statically linked via `--target x86_64-unknown-linux-musl` plus
//! the `+crt-static` rustflag in this crate's `.cargo/config.toml`.
//! That gives us a position-independent ELF with no dynamic-linker
//! dependency, runnable inside any kernel 3.2+ regardless of host
//! libc.

use std::os::unix::process::CommandExt;
use std::process::Command;

fn main() {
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
