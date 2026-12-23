// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Agora's start-up clock check, as the shipped binary runs it (owed
//! release-readiness/t8/05).

use std::io::BufRead as _;
use std::path::Path;
use std::process::{Command, Stdio};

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
