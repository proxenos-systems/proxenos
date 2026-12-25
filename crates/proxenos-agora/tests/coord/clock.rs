// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Agora's start-up clock check, as the shipped binary runs it (owed
//! release-readiness/t8/05).

use std::io::BufRead as _;
use std::path::Path;
use std::process::{Command, Stdio};
#[cfg(unix)]
use std::time::{Duration, Instant};

/// The real binary answers by its exit code and prints nothing: on Linux
/// whether the machine's clock is synchronised, elsewhere that it cannot tell.
/// The codes are `proxenos_agora::clock`'s: 10 yes, 11 no, 12 cannot tell.
#[test]
fn the_shipped_binary_answers_the_clock_probe_by_its_exit_code() {
    let out = Command::new(env!("CARGO_BIN_EXE_proxenos-agora"))
        .arg(proxenos_agora::clock::PROBE_ARG)
        .output()
        .expect("agora starts");
    let answers: &[i32] = if cfg!(target_os = "linux") {
        &[10, 11]
    } else {
        &[12]
    };
    let code = out.status.code().expect("an exit code");
    assert!(answers.contains(&code), "{out:?}");
    assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
}

/// The check comes after the config is loaded and before the boot snapshot is
/// read. With no snapshot there, the first line agora logs is still the one
/// about the clock, whatever this machine's clock is; with no config, it logs
/// none.
#[test]
fn the_shipped_binary_checks_the_clock_between_its_config_and_its_boot_snapshot() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root_pub = dir.path().join("root-pub.sec1");
    std::fs::write(&root_pub, b"never judged: the snapshot is missing").expect("root_pub");
    let config = dir.path().join("agora.toml");
    std::fs::write(
        &config,
        format!(
            "root_pub = '{}'\nboot_snapshot = '{}'\n[relay]\nhttp_bind = '127.0.0.1:0'\n",
            root_pub.display(),
            dir.path().join("absent-snapshot.bin").display()
        ),
    )
    .expect("config");
    let first_line = |config: &Path| {
        let mut agora = Command::new(env!("CARGO_BIN_EXE_proxenos-agora"))
            .arg("--config")
            .arg(config)
            .env_remove("RUST_LOG")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("agora starts");
        let mut line = String::new();
        std::io::BufReader::new(agora.stdout.take().expect("piped"))
            .read_line(&mut line)
            .expect("UTF-8");
        // It may be in its wait, or have ended at the missing snapshot.
        let _ = agora.kill();
        agora.wait().expect("its end");
        line
    };
    let line = first_line(&config);
    assert!(line.contains("the box clock"), "{line:?}");
    let line = first_line(&dir.path().join("absent.toml"));
    assert!(line.is_empty(), "{line:?}");
}

/// The child that is asked comes from the binary that is running, also when an
/// install has replaced its file. The config is a named pipe, so the file is
/// replaced after agora has started and before it asks. The new file would
/// answer "cannot tell", as would a child that does not start.
#[cfg(target_os = "linux")]
#[test]
fn a_replaced_binary_still_gets_its_answer_about_the_clock() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let at = |name: &str| dir.path().join(name);
    std::fs::copy(env!("CARGO_BIN_EXE_proxenos-agora"), at("agora")).expect("copy");
    std::fs::write(at("new"), "#!/bin/sh\nexit 12\n").expect("the new file");
    std::fs::set_permissions(at("new"), PermissionsExt::from_mode(0o755)).expect("its mode");
    std::fs::write(at("root.pub"), b"never judged").expect("root_pub");
    let pipe = at("agora.toml");
    let made = Command::new("mkfifo").arg(&pipe).status();
    assert!(made.expect("mkfifo").success());
    let config = format!(
        "root_pub = {:?}\nboot_snapshot = {:?}\n[relay]\nhttp_bind = \"127.0.0.1:0\"\n",
        at("root.pub"),
        at("absent-snapshot"),
    );

    let mut agora = Command::new(at("agora"))
        .arg("--config")
        .arg(&pipe)
        .env_remove("RUST_LOG")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("agora starts");
    std::fs::rename(at("new"), at("agora")).expect("the install");
    // On a thread of its own: an agora that has ended opens no pipe.
    std::thread::spawn(move || std::fs::write(pipe, config));
    let mut line = String::new();
    std::io::BufReader::new(agora.stdout.take().expect("piped"))
        .read_line(&mut line)
        .expect("UTF-8");
    let _ = agora.kill();
    agora.wait().expect("its end");
    // "is synchronised" or "is not synchronised", whatever this machine's is.
    assert!(line.contains("the box clock is "), "{line:?}");
}

/// An agora that a test started: killed on every way out of that test. One
/// that has ended already is left alone.
#[cfg(unix)]
struct Started(std::process::Child);

#[cfg(unix)]
impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A reload sent while agora reads its boot snapshot is caught by the run
/// loop's own listener, in both modes. This test runs itself once more, as
/// agora, whose snapshot is a named pipe with bytes that are no snapshot: the
/// reload is sent while agora reads them, then the pipe is closed. So agora
/// ends with its own error, before anything binds; a reload with no listener
/// yet ends the process first. That process holds no listener of `main`'s,
/// which would hide the difference.
#[cfg(unix)]
#[tokio::test]
async fn a_reload_while_the_boot_snapshot_is_read_does_not_end_agora() {
    const AGORA: &str = "PROXENOS_AGORA_TEST_CONFIG";
    if let Some(path) = std::env::var_os(AGORA) {
        let config = proxenos_agora::Config::load(Path::new(&path)).expect("config");
        let ended = proxenos_agora::run(config).await.expect_err("no snapshot");
        assert!(ended.to_string().contains("failed verification"), "{ended}");
        return;
    }
    let root = proxenos_mesh_cert::MeshRoot::generate().root_public_sec1();
    for hosted in [true, false] {
        let dir = tempfile::tempdir().expect("tempdir");
        let at = |name: &str| dir.path().join(name);
        std::fs::write(at("root.pub"), &root).expect("root_pub");
        let pipe = at("snapshot");
        let made = Command::new("mkfifo").arg(&pipe).status();
        assert!(made.expect("mkfifo").success());
        let mut config = format!(
            "root_pub = {:?}\nboot_snapshot = {pipe:?}\n[relay]\nhttp_bind = \"127.0.0.1:0\"\n",
            at("root.pub"),
        );
        if hosted {
            config += &format!(
                "[relay.entitlement]\nissuer_pubs = [{:?}]\n[coordinator]\ntransport_key = {:?}\n",
                at("root.pub"),
                at("absent.key"),
            );
        }
        std::fs::write(at("agora.toml"), config).expect("config");
        let agora = Command::new(std::env::current_exe().expect("this test binary"))
            .args(["--exact", "--nocapture"])
            .arg("clock::a_reload_while_the_boot_snapshot_is_read_does_not_end_agora")
            .env(AGORA, at("agora.toml"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .expect("agora");
        let mut agora = Started(agora);
        // More than any pipe holds, so agora reads by the time it is written.
        // That the pipe is open is not enough: agora may still be in its own
        // open, which the reload breaks off, and on macOS the repeated one
        // waits for a writer that has gone by then. On a thread of its own: an
        // agora that ended before would hold it forever.
        let (tell, written) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let snapshot = std::fs::File::options().write(true).open(pipe);
            tell.send(snapshot.and_then(|mut snapshot| {
                let bytes = b"no snapshot".repeat(200_000);
                std::io::Write::write_all(&mut snapshot, &bytes)?;
                Ok(snapshot)
            }))
        });
        let snapshot = written.recv_timeout(Duration::from_secs(30));
        let snapshot = snapshot.expect("agora reads the pipe").expect("write");
        let reload = format!("kill -s HUP {}", agora.0.id());
        let sent = Command::new("/bin/sh").args(["-c", &reload]).status();
        assert!(sent.expect("sh").success());
        drop(snapshot);
        let deadline = Instant::now() + Duration::from_secs(30);
        let ended = loop {
            if let Some(ended) = agora.0.try_wait().expect("its end") {
                break ended;
            }
            assert!(
                Instant::now() < deadline,
                "hosted {hosted}: agora still runs 30 s after its snapshot's end; it is killed"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(ended.success(), "hosted {hosted}: {ended:?}");
    }
}
