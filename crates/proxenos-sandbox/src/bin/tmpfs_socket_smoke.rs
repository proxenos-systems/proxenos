// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Milestone-4.1 kernel-feature probe.
//!
//! Verifies that the running kernel supports bind-mounting a Unix
//! domain socket from a tmpfs (`$XDG_RUNTIME_DIR`) into a private
//! mount namespace and that a process inside that namespace can
//! `connect()` to the bind-mounted path. The outcome decides where
//! Phase 4 puts the daemon's IPC socket:
//!
//! - **OK**: keep the daemon socket at
//!   `$XDG_RUNTIME_DIR/proxenos-${uid}.sock` (tmpfs); the
//!   native-Linux backend bind-mounts it into the container at
//!   `/run/proxenos/daemon.sock`.
//! - **FALLBACK**: move the daemon socket to
//!   `${state_dir}/sockets/daemon.sock` (regular filesystem); the
//!   container bind-mounts that path instead.
//!
//! The probe is structured as two roles served by the same binary:
//!
//! - **Probe role** (default): re-executes itself with
//!   `PROXENOS_SMOKE_LISTENER=1` set; that child does the listener
//!   bind in the parent mount namespace. The probe process is
//!   single-threaded (the listener is in a *separate* process, not
//!   a thread) which is required because `CLONE_NEWUSER` rejects
//!   multi-threaded callers with `EINVAL`. After the listener
//!   reports `READY`, the probe `unshare`s `NEWUSER | NEWNS`,
//!   writes the userns id-maps, marks `/` `MS_PRIVATE | MS_REC`,
//!   bind-mounts the host UDS onto a regular-file target in
//!   `/tmp`, and `connect()`s to that path.
//! - **Listener role**: the child invocation. Binds the UDS, prints
//!   `READY` on stdout, accepts one connection, echoes one byte,
//!   exits.
//!
//! Not added to CI in milestone 4.1 — a non-zero exit on a host
//! that lacks unprivileged-userns support would block CI without
//! informing anything. The kernel floor we care about is 5.15
//! (lowest WSL2-stable); unprivileged userns landed in 3.8.
//!
//! `cargo run -p proxenos-sandbox --bin tmpfs-socket-smoke`

#[cfg(target_os = "linux")]
const LISTENER_ENV: &str = "PROXENOS_SMOKE_LISTENER";

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    if std::env::var_os(LISTENER_ENV).is_some() {
        linux::run_listener()
    } else {
        linux::run_probe()
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!(
        "tmpfs-socket-smoke is Linux-only \
         (validates tmpfs UDS bind-mount across mount namespaces); \
         skipping on this platform."
    );
    std::process::ExitCode::SUCCESS
}

#[cfg(target_os = "linux")]
mod linux {
    use crate::LISTENER_ENV;
    use rustix::mount::{MountPropagationFlags, mount_bind, mount_change};
    use rustix::thread::{UnshareFlags, unshare_unsafe};
    use std::fs;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::process::{Command, ExitCode, Stdio};
    use std::time::Duration;

    pub fn run_listener() -> ExitCode {
        let path = match std::env::args().nth(1) {
            Some(p) => PathBuf::from(p),
            None => {
                eprintln!("listener: missing socket-path argument");
                return ExitCode::from(2);
            }
        };
        let listener = match UnixListener::bind(&path) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("listener: bind {}: {e}", path.display());
                return ExitCode::from(2);
            }
        };
        // Signal readiness to the probe process.
        println!("READY");
        if std::io::stdout().flush().is_err() {
            return ExitCode::from(2);
        }
        let (mut conn, _addr) = match listener.accept() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("listener: accept: {e}");
                return ExitCode::from(2);
            }
        };
        if conn
            .set_read_timeout(Some(Duration::from_secs(10)))
            .is_err()
        {
            return ExitCode::from(2);
        }
        let mut buf = [0u8; 1];
        if let Err(e) = conn.read_exact(&mut buf) {
            eprintln!("listener: read: {e}");
            return ExitCode::from(2);
        }
        if let Err(e) = conn.write_all(&buf) {
            eprintln!("listener: echo: {e}");
            return ExitCode::from(2);
        }
        ExitCode::SUCCESS
    }

    pub fn run_probe() -> ExitCode {
        let uid = rustix::process::getuid().as_raw();
        let gid = rustix::process::getgid().as_raw();

        let xdg = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(format!("/run/user/{uid}")));
        let smoke_dir = xdg.join("proxenos-smoke");
        let host_path = smoke_dir.join("test.sock");
        // Per-pid suffix so concurrent runs (and stale failed runs)
        // do not collide on the bind-mount target.
        let target_path = PathBuf::from(format!(
            "/tmp/proxenos-smoke-target-{}.sock",
            std::process::id()
        ));

        let _ = fs::remove_file(&host_path);
        let _ = fs::remove_file(&target_path);
        if let Err(e) = fs::create_dir_all(&smoke_dir) {
            return fallback(format!("create {}: {e}", smoke_dir.display()));
        }

        // Spawn the listener child. It binds the UDS in the parent
        // mount namespace and prints READY when ready.
        let exe = match std::env::current_exe() {
            Ok(e) => e,
            Err(e) => {
                cleanup(&host_path, &smoke_dir, &target_path);
                return fallback(format!("current_exe: {e}"));
            }
        };
        let mut child = match Command::new(&exe)
            .arg(&host_path)
            .env(LISTENER_ENV, "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                cleanup(&host_path, &smoke_dir, &target_path);
                return fallback(format!("spawn listener: {e}"));
            }
        };
        let stdout = child.stdout.take().expect("piped stdout");
        let mut reader = BufReader::new(stdout);
        let mut ready_line = String::new();
        if let Err(e) = reader.read_line(&mut ready_line) {
            let _ = child.kill();
            let _ = child.wait();
            cleanup(&host_path, &smoke_dir, &target_path);
            return fallback(format!("read READY from listener: {e}"));
        }
        if ready_line.trim() != "READY" {
            let _ = child.kill();
            let _ = child.wait();
            cleanup(&host_path, &smoke_dir, &target_path);
            return fallback(format!(
                "listener did not signal READY (got {ready_line:?})"
            ));
        }

        // Probe process is still single-threaded (the listener is in
        // a separate process, not a thread) -- CLONE_NEWUSER will
        // accept the call.
        //
        // SAFETY: `unshare_unsafe` is marked unsafe to flag the
        // FILES-flag hazard (FDs created on one thread becoming
        // unreachable from another). We pass NEWUSER and NEWNS only;
        // neither flag affects FD inheritance, and the probe process
        // has no other threads.
        let unshare_res = unsafe { unshare_unsafe(UnshareFlags::NEWUSER | UnshareFlags::NEWNS) };
        if let Err(e) = unshare_res {
            let _ = child.kill();
            let _ = child.wait();
            cleanup(&host_path, &smoke_dir, &target_path);
            return fallback(format!(
                "unshare(NEWUSER|NEWNS): {e} (errno={})",
                e.raw_os_error()
            ));
        }

        // Inside the new userns: deny setgroups, then identity-map
        // the real uid/gid to root in the new userns. setgroups must
        // be denied before gid_map can be written by an
        // unprivileged caller.
        if let Err(e) = fs::write("/proc/self/setgroups", "deny") {
            return cleanup_and_fallback(
                child,
                &host_path,
                &smoke_dir,
                &target_path,
                format!("write /proc/self/setgroups: {e}"),
            );
        }
        if let Err(e) = fs::write("/proc/self/uid_map", format!("0 {uid} 1\n")) {
            return cleanup_and_fallback(
                child,
                &host_path,
                &smoke_dir,
                &target_path,
                format!("write /proc/self/uid_map: {e}"),
            );
        }
        if let Err(e) = fs::write("/proc/self/gid_map", format!("0 {gid} 1\n")) {
            return cleanup_and_fallback(
                child,
                &host_path,
                &smoke_dir,
                &target_path,
                format!("write /proc/self/gid_map: {e}"),
            );
        }

        // Make `/` MS_PRIVATE recursively so the bind-mount we are
        // about to add stays in this process's namespace and does
        // not leak back to the parent at unmount.
        if let Err(e) = mount_change(
            "/",
            MountPropagationFlags::PRIVATE | MountPropagationFlags::REC,
        ) {
            return cleanup_and_fallback(
                child,
                &host_path,
                &smoke_dir,
                &target_path,
                format!("mount_change(/, PRIVATE|REC): {e}"),
            );
        }

        // Pre-create the target as an empty regular file. Linux's
        // mount() lets a bind-mount source replace the dentry of any
        // pre-existing target; the post-mount stat() returns the
        // source inode (a UDS), which `connect()` accepts.
        if let Err(e) = fs::write(&target_path, []) {
            return cleanup_and_fallback(
                child,
                &host_path,
                &smoke_dir,
                &target_path,
                format!("touch {}: {e}", target_path.display()),
            );
        }

        if let Err(e) = mount_bind(&host_path, &target_path) {
            return cleanup_and_fallback(
                child,
                &host_path,
                &smoke_dir,
                &target_path,
                format!(
                    "mount_bind {} -> {}: {e}",
                    host_path.display(),
                    target_path.display()
                ),
            );
        }

        let connect_res = (|| -> std::io::Result<()> {
            let mut stream = UnixStream::connect(&target_path)?;
            stream.set_write_timeout(Some(Duration::from_secs(2)))?;
            stream.set_read_timeout(Some(Duration::from_secs(5)))?;
            stream.write_all(&[0xAB])?;
            let mut buf = [0u8; 1];
            stream.read_exact(&mut buf)?;
            if buf[0] != 0xAB {
                return Err(std::io::Error::other(format!(
                    "echo mismatch: got {:#x}",
                    buf[0]
                )));
            }
            Ok(())
        })();

        let listener_status = child.wait();
        cleanup(&host_path, &smoke_dir, &target_path);

        match (connect_res, listener_status) {
            (Ok(()), Ok(s)) if s.success() => {
                let release = uname_release();
                println!(
                    "OK: tmpfs UDS bind-mount works on kernel {release} \
                     -- daemon socket stays at $XDG_RUNTIME_DIR/proxenos-${{uid}}.sock"
                );
                ExitCode::SUCCESS
            }
            (Err(e), _) => fallback(format!("connect to bind-mounted UDS: {e}")),
            (Ok(()), Ok(s)) => fallback(format!("listener exited with status {s:?}")),
            (Ok(()), Err(e)) => fallback(format!("waitpid listener: {e}")),
        }
    }

    fn cleanup_and_fallback(
        mut child: std::process::Child,
        host_path: &Path,
        smoke_dir: &Path,
        target_path: &Path,
        reason: String,
    ) -> ExitCode {
        let _ = child.kill();
        let _ = child.wait();
        cleanup(host_path, smoke_dir, target_path);
        fallback(reason)
    }

    fn fallback(reason: String) -> ExitCode {
        eprintln!(
            "FALLBACK: {reason} -- daemon socket should live at \
             ${{state_dir}}/sockets/daemon.sock"
        );
        ExitCode::from(1)
    }

    fn cleanup(host_path: &Path, smoke_dir: &Path, target_path: &Path) {
        let _ = fs::remove_file(host_path);
        let _ = fs::remove_dir_all(smoke_dir);
        let _ = fs::remove_file(target_path);
    }

    fn uname_release() -> String {
        rustix::system::uname()
            .release()
            .to_string_lossy()
            .into_owned()
    }
}
