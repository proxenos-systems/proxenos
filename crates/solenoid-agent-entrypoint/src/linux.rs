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

#![cfg(target_os = "linux")]

use std::os::unix::process::CommandExt;
use std::process::Command;

pub fn run() {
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
    match daemon_main() {
        Ok(()) => std::process::exit(0),
        Err(e) => {
            eprintln!("solenoid-agent-entrypoint: --daemon: {e}");
            std::process::exit(1);
        }
    }
}

/// Real `--daemon` body: connect, handshake, dispatch frames.
fn daemon_main() -> Result<(), String> {
    let sandbox_id_str = std::env::var("SOLENOID_SANDBOX_ID")
        .map_err(|_| "SOLENOID_SANDBOX_ID env var not set".to_string())?;
    let nonce_hex = std::env::var("SOLENOID_SANDBOX_NONCE")
        .map_err(|_| "SOLENOID_SANDBOX_NONCE env var not set".to_string())?;

    let sandbox_id_bytes = parse_sandbox_id(&sandbox_id_str)?;
    let nonce_bytes = parse_nonce_hex(&nonce_hex)?;

    let mut stream = std::os::unix::net::UnixStream::connect("/run/solenoid/daemon.sock")
        .map_err(|e| format!("connect daemon socket: {e}"))?;

    // Send SandboxControlHello as a ClientFrame at tag 50.
    let hello = build_hello_frame(sandbox_id_bytes, nonce_bytes);
    send_framed(&mut stream, &hello)?;

    // Expect SandboxControlReady. Anything else (Error or other
    // body) means rejection.
    let ready: solenoid_proto::ipc::ServerFrame = recv_framed(&mut stream)?;
    match ready.body {
        Some(solenoid_proto::ipc::server_frame::Body::SandboxControlReady(_)) => {}
        Some(solenoid_proto::ipc::server_frame::Body::Error(err)) => {
            return Err(format!("handshake rejected: {} {}", err.code, err.message));
        }
        other => {
            return Err(format!(
                "handshake rejected: unexpected ServerFrame body: {other:?}"
            ));
        }
    }

    // Switch to SandboxControlFrame protocol. Send EntrypointHello
    // first, then enter the dispatch loop.
    let writer = std::sync::Arc::new(std::sync::Mutex::new(
        stream
            .try_clone()
            .map_err(|e| format!("clone daemon socket: {e}"))?,
    ));
    send_control_frame(
        &writer,
        solenoid_proto::sandbox_control::SandboxControlFrame {
            body: Some(
                solenoid_proto::sandbox_control::sandbox_control_frame::Body::EntrypointHello(
                    solenoid_proto::sandbox_control::EntrypointHello {
                        entrypoint_version: env!("CARGO_PKG_VERSION").to_string(),
                        libc: "musl".to_string(),
                    },
                ),
            ),
        },
    )?;

    // Main inbound loop. Sequential reads from `stream`; per-exec
    // workers handle children + outbound writes via the shared
    // writer mutex.
    loop {
        let frame: solenoid_proto::sandbox_control::SandboxControlFrame =
            match recv_framed(&mut stream) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("solenoid-agent-entrypoint: peer closed or recv error: {e}");
                    return Ok(());
                }
            };
        use solenoid_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
        match frame.body {
            Some(ScfBody::ExecRequest(req)) => {
                let writer = writer.clone();
                std::thread::spawn(move || {
                    if let Err(e) = handle_exec_request(req, writer) {
                        eprintln!("solenoid-agent-entrypoint: exec_request error: {e}");
                    }
                });
            }
            Some(ScfBody::SignalRequest(req)) => {
                // exec_id == 0 means "signal the entrypoint
                // (and propagate to children)". For 4.4c-1 we
                // forward to all known children by signaling
                // process group. Per-exec_id signaling lives in
                // a future milestone if we add a child registry.
                if req.exec_id == 0 {
                    // SAFETY: kill(0, signal) signals the calling
                    // process group; safe FFI.
                    unsafe {
                        libc::kill(0, req.signal);
                    }
                }
            }
            Some(ScfBody::ShutdownRequest(_)) => {
                return Ok(());
            }
            other => {
                eprintln!("solenoid-agent-entrypoint: unexpected inbound frame: {other:?}");
            }
        }
    }
}

fn parse_sandbox_id(s: &str) -> Result<[u8; 16], String> {
    // SandboxId Display impl is the UUID string form. Parse hex
    // groups separated by dashes.
    let raw: String = s.chars().filter(|c| *c != '-').collect();
    if raw.len() != 32 {
        return Err(format!(
            "SOLENOID_SANDBOX_ID expected 32 hex chars (no dashes), got {}",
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
        return Err(format!(
            "SOLENOID_SANDBOX_NONCE expected 64 hex chars, got {}",
            s.len()
        ));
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
) -> solenoid_proto::ipc::ClientFrame {
    solenoid_proto::ipc::ClientFrame {
        request_id: 1,
        body: Some(
            solenoid_proto::ipc::client_frame::Body::SandboxControlHello(
                solenoid_proto::ipc::SandboxControlHello {
                    sandbox_id_bytes: sandbox_id_bytes.to_vec(),
                    nonce: nonce_bytes.to_vec(),
                },
            ),
        ),
    }
}

/// Length-prefixed prost write: 4-byte big-endian length + bytes.
/// Matches the framing the daemon's `Connection` uses.
fn send_framed<W: std::io::Write, M: prost::Message>(w: &mut W, msg: &M) -> Result<(), String> {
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

fn recv_framed<R: std::io::Read, M: prost::Message + Default>(r: &mut R) -> Result<M, String> {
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
    writer: &std::sync::Arc<std::sync::Mutex<std::os::unix::net::UnixStream>>,
    frame: solenoid_proto::sandbox_control::SandboxControlFrame,
) -> Result<(), String> {
    let mut guard = writer
        .lock()
        .map_err(|_| "writer mutex poisoned".to_string())?;
    send_framed(&mut *guard, &frame)
}

fn handle_exec_request(
    req: solenoid_proto::sandbox_control::ExecRequest,
    writer: std::sync::Arc<std::sync::Mutex<std::os::unix::net::UnixStream>>,
) -> Result<(), String> {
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

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("spawn {}: {e}", req.argv[0]))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    // Two reader threads forward stdout/stderr chunks back to the
    // daemon. They exit on EOF.
    let exec_id = req.exec_id;
    let stdout_writer = writer.clone();
    let stdout_handle = std::thread::spawn(move || {
        if let Some(s) = stdout {
            forward_pipe(
                s,
                exec_id,
                solenoid_proto::sandbox_control::exec_output::Stream::Stdout,
                stdout_writer,
            );
        }
    });
    let stderr_writer = writer.clone();
    let stderr_handle = std::thread::spawn(move || {
        if let Some(s) = stderr {
            forward_pipe(
                s,
                exec_id,
                solenoid_proto::sandbox_control::exec_output::Stream::Stderr,
                stderr_writer,
            );
        }
    });

    let status = child.wait().map_err(|e| format!("wait: {e}"))?;
    let _ = stdout_handle.join();
    let _ = stderr_handle.join();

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

fn forward_pipe<R: std::io::Read>(
    mut r: R,
    exec_id: i64,
    stream: solenoid_proto::sandbox_control::exec_output::Stream,
    writer: std::sync::Arc<std::sync::Mutex<std::os::unix::net::UnixStream>>,
) {
    let mut buf = [0u8; 4096];
    loop {
        match r.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => {
                let frame = solenoid_proto::sandbox_control::SandboxControlFrame {
                    body: Some(
                        solenoid_proto::sandbox_control::sandbox_control_frame::Body::ExecOutput(
                            solenoid_proto::sandbox_control::ExecOutput {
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
    writer: &std::sync::Arc<std::sync::Mutex<std::os::unix::net::UnixStream>>,
    exec_id: i64,
    exit_code: i32,
    signal: i32,
) -> Result<(), String> {
    let frame = solenoid_proto::sandbox_control::SandboxControlFrame {
        body: Some(
            solenoid_proto::sandbox_control::sandbox_control_frame::Body::ExitFrame(
                solenoid_proto::sandbox_control::ExitFrame {
                    exec_id,
                    exit_code,
                    signal,
                },
            ),
        ),
    };
    send_control_frame(writer, frame)
}

fn run_argv(cmd: &str, args: &[String]) -> ! {
    // CommandExt::exec replaces the current process image; on
    // success it does not return. The Err arm fires only when
    // the requested binary cannot be loaded (ENOENT, EACCES, etc.).
    let err = Command::new(cmd).args(args).exec();
    eprintln!("solenoid-agent-entrypoint: exec {cmd}: {err}");
    std::process::exit(127);
}
