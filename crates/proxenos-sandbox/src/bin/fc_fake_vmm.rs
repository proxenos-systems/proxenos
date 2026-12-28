// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `fc-fake-vmm` — a stand-in for the `firecracker` binary, used ONLY
//! by `FirecrackerBackend`'s hermetic integration tests (byzantion/8.1)
//! so the full create→configure→spawn→killpg lifecycle runs with NO
//! KVM and NO real VMM.
//!
//! It answers exactly the two surfaces the backend touches:
//!
//! - `--version` → prints a line carrying the pinned version substring
//!   and exits 0 (so a probe, if a test runs one, is satisfied).
//! - `--api-sock <path>` → binds a `UnixListener` at `<path>` and
//!   normally answers each request with `204 No Content`, then stays alive
//!   (blocked in `accept`) as the "running VM" the test can `killpg`.
//!
//! It never binds the guest-side vsock muxes (`v.sock_5200x`) — those
//! belong to the backend — and it never reads the guest image paths
//! the backend PUTs (it just 204s them). The test drives the guest
//! side of the control mux itself.
//!
//! It DOES append every raw request it receives to
//! `<api-sock-dir>/fc-fake-vmm-capture.log`, so an integration test can
//! assert what the backend actually PUT — specifically the `/boot-source`
//! `boot_args` (the kernel cmdline), including the byzantion/8.2
//! `proxenos.seccomp=allowlist` + `PROXENOS_LANDLOCK_*` tokens. The capture
//! path is DERIVED from `--api-sock` (a sibling file) rather than an env
//! var, so the test needs no process-global env mutation.
//!
//! On `InstanceStart` it also probes whether the agent mux accepts a connection,
//! BEFORE replying. Checking the path after backend `create()` returns
//! cannot prove bind-before-start: a bind moved after the API response would
//! otherwise satisfy exactly the same assertion.
//!
//! A fixture-local `fc-fake-vmm-refuse-start` file under `<state_dir>`
//! makes InstanceStart return 500. Before replying, the helper writes the
//! sandbox ID to `fc-fake-vmm-refused-sandbox` there, outside the directory
//! rollback removes, so the test can inspect cleanup of that exact ID.
//!
//! Once started, it exits 0 when a file `fc-fake-vmm-exit` appears beside its API
//! socket: a guest that powered itself off.
//!
//! `--leader-exits` (Linux) ends the main thread and leaves another one
//! running: `/proc/<pid>/stat` then says zombie, and the process is there.

#[cfg(unix)]
fn main() {
    use std::io::Write;
    use std::os::unix::net::UnixListener;

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        // Must pass the probe's check: the pinned line at or above its
        // floor (a `-fake` suffix AT the floor would read as a pre-release).
        println!("Firecracker v1.19.0 (fc-fake-vmm)");
        return;
    }
    #[cfg(target_os = "linux")]
    if args.iter().any(|a| a == "--leader-exits") {
        std::thread::spawn(|| {
            loop {
                std::thread::park();
            }
        });
        // SAFETY: `exit(2)` ends the calling thread alone and touches no memory;
        // the other thread borrows nothing from this one's stack.
        unsafe { libc::syscall(libc::SYS_exit, 0) };
    }

    let api_sock = args
        .iter()
        .position(|a| a == "--api-sock")
        .and_then(|i| args.get(i + 1))
        .expect("fc-fake-vmm requires --api-sock <path>");

    // The request-capture log sits beside the API socket (same per-sandbox
    // dir the backend created); the integration test reads it back.
    let capture = std::path::Path::new(api_sock)
        .parent()
        .map(|d| d.join("fc-fake-vmm-capture.log"));

    let listener = UnixListener::bind(api_sock).expect("bind fake API socket");
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        // Read the FULL request (headers + Content-Length body) so a
        // segmented `/boot-source` PUT can't truncate the capture the test
        // asserts against — a single `read()` is not guaranteed to return a
        // whole request over a stream socket.
        let req = read_full_request(&mut stream);
        // Append the raw request BEFORE responding, so once the client sees
        // the 204 for request N the capture for N is already durable.
        if let Some(ref cap) = capture
            && let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(cap)
        {
            let _ = f.write_all(&req);
        }
        if req.starts_with(b"PUT /actions ") {
            let body_start = req
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
                .expect("the complete API request has a header terminator")
                + 4;
            let body: serde_json::Value =
                serde_json::from_slice(&req[body_start..]).expect("the actions body is JSON");
            if body.get("action_type").and_then(serde_json::Value::as_str) == Some("InstanceStart")
            {
                let dir = std::path::Path::new(api_sock)
                    .parent()
                    .expect("the API socket has a sandbox directory");
                // A leftover socket inode is not a live listener. This
                // connection queues before the backend starts its accept loop.
                let agent_mux_bound =
                    std::os::unix::net::UnixStream::connect(dir.join("v.sock_52007")).is_ok();
                let observation = serde_json::json!({ "agent_mux_bound": agent_mux_bound });
                std::fs::write(
                    dir.join("fc-fake-vmm-start.json"),
                    serde_json::to_vec(&observation).unwrap(),
                )
                .expect("record the mux state before acknowledging InstanceStart");
                let exit = dir.join("fc-fake-vmm-exit");
                std::thread::spawn(move || {
                    while !exit.exists() {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                    std::process::exit(0);
                });
                if let Some(state_dir) = std::path::Path::new(api_sock).ancestors().nth(3)
                    && state_dir.join("fc-fake-vmm-refuse-start").exists()
                {
                    let sandbox_id = dir
                        .file_name()
                        .expect("the API socket has a sandbox directory");
                    std::fs::write(
                        state_dir.join("fc-fake-vmm-refused-sandbox"),
                        sandbox_id.as_encoded_bytes(),
                    )
                    .expect("record refused sandbox ID");
                    let _ = stream.write_all(
                        b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n",
                    );
                    continue;
                }
            }
        }
        let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\n\r\n");
        // Drop closes the connection — the backend reads to EOF.
    }
}

/// Read one complete HTTP/1.1 request from `stream`: accumulate until the
/// `\r\n\r\n` header terminator is present AND the declared `Content-Length`
/// body bytes have arrived (or the peer closes / errors). The Firecracker
/// API requests the backend sends are small JSON PUTs, but a single `read()`
/// on a `SOCK_STREAM` may return a partial request — this makes the capture
/// deterministic regardless of segmentation.
#[cfg(unix)]
fn read_full_request(stream: &mut std::os::unix::net::UnixStream) -> Vec<u8> {
    use std::io::Read;
    let mut data = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let body_start = pos + 4;
            let want = content_length(&data[..pos]);
            if data.len() >= body_start + want {
                break;
            }
        }
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => data.extend_from_slice(&buf[..n]),
        }
    }
    data
}

/// Parse the `Content-Length` header value (case-insensitive) from a request
/// header block, or 0 if absent/unparseable.
#[cfg(unix)]
fn content_length(headers: &[u8]) -> usize {
    let text = String::from_utf8_lossy(headers);
    for line in text.split("\r\n") {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            return v.trim().parse().unwrap_or(0);
        }
    }
    0
}

#[cfg(not(unix))]
fn main() {
    // The Firecracker backend and its tests are Linux-only; this stub
    // exists so the crate's integration test can name it via
    // CARGO_BIN_EXE. On non-unix it is never invoked.
    eprintln!("fc-fake-vmm is a unix-only test helper");
    std::process::exit(1);
}
