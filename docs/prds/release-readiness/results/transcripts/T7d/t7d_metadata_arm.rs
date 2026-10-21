// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// T7d MEASUREMENT ONLY: appended to a scratch copy of tests/integration/native_linux.rs on odin, never built from the repo (this copy is the transcript). Arm (a):
// does a metadata write in one rootless sandbox reach a second sandbox that
// shares the same base image?

async fn t7d_exec_sh(
    harness: &Harness,
    id: proxenos_types::SandboxId,
    script: &str,
) -> String {
    use proxenos_sandbox::ExecCommand;
    let backend = harness.backend.clone();
    let (_u, _s, pass) = issue_sandbox_lifecycle(harness).await;
    let script = script.to_string();
    let r = await_handshake_then(&backend, id, Duration::from_secs(5), || async {
        backend
            .exec_in(
                pass,
                id,
                ExecCommand {
                    argv: vec!["/bin/sh".into(), "-c".into(), script.clone()],
                    env: vec![],
                    cwd: None,
                    stdin: None,
                    capture_stdout: true,
                    capture_stderr: true,
                    wall_time: Duration::from_secs(20),
                },
            )
            .await
    })
    .await
    .expect("handshake")
    .expect("exec");
    format!(
        "exit={:?}\nstdout:\n{}stderr:\n{}",
        r.exit_code,
        String::from_utf8_lossy(&r.stdout.unwrap_or_default()),
        String::from_utf8_lossy(&r.stderr.unwrap_or_default())
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn t7d_measure_metadata_write_crosses_sandboxes() {
    let _serial = serial_guard().await;
    assert!(should_skip().is_none(), "T7D-MEASURE: host would skip: {:?}", should_skip());
    let harness = build_harness().await.expect("T7D-MEASURE: prebuilt rootfs");
    let mut ids = Vec::new();
    for _ in 0..2 {
        let (user_id, session_id, pass) = issue_sandbox_lifecycle(&harness).await;
        let sb = harness
            .backend
            .create(pass, fixture_spec(), user_id, None, session_id, proxenos_sandbox::EgressCapabilities::default())
            .await
            .expect("T7D-MEASURE: create");
        ids.push(sb.id);
    }
    let f = "/etc/debian_version";
    let a = t7d_exec_sh(
        &harness,
        ids[0],
        &format!(
            "id; stat -c 'before mode=%a mtime=%Y owner=%u' {f}; \
             chmod 000 {f}; echo chmod_rc=$?; \
             touch -d 2000-01-01T00:00:00Z {f}; echo touch_rc=$?; \
             echo x >> {f}; echo append_rc=$?; \
             rm -f {f}; echo unlink_rc=$?; \
             stat -c 'after mode=%a mtime=%Y' {f}"
        ),
    )
    .await;
    eprintln!("T7D-MEASURE sandbox A:\n{a}");
    let b = t7d_exec_sh(&harness, ids[1], &format!("stat -c 'B sees mode=%a mtime=%Y' {f}; cat {f}; echo cat_rc=$?")).await;
    eprintln!("T7D-MEASURE sandbox B:\n{b}");
    eprintln!("T7D-MEASURE host: uid={} ", rustix::process::getuid().as_raw());
}
