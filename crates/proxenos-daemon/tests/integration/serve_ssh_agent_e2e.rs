// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/4.2 P4-28 through a REAL `proxd`: `[mesh].serve_ssh_agent` ABSENT is
//! OFF, end to end.
//!
//! The unit pins each hold one link on its own inputs — the table's parse, the
//! startup refusal's absent arm, the mesh crate's ALPN-iff-handler rule — and
//! none holds the WIRING between them: `main.rs` reads the key with a default,
//! and flipping that default left all three green (`docs/future/0140`). This
//! suite starts two daemons that differ ONLY in the key and reads what each
//! printed at startup.
//!
//! The observable is the key-holding handler's own startup WARN. It is emitted
//! in the same branch that builds the handler — and the handler is what the
//! supervisor offers `proxenos/ssh-agent/1` for — and a boot with no grant set
//! always takes its "unknown" arm (P4-28's third leg, pinned here at the
//! startup call site; `grants::install`'s pin drives the function directly).
//! `mesh_started` is the barrier: the supervisor logs it after the handler
//! decision, in the same task, to the same writer.
//!
//! Both daemons are handed an explicit upstream socket, so the absent seat's
//! silence is the DEFAULT's doing — not the startup refusal's, and not an
//! inherited `SSH_AUTH_SOCK`'s absence.

#[cfg(target_os = "macos")]
use crate::common::ensure_proxd_signed;
use crate::isolated::ReapOnDrop;
use anyhow::{Context as _, Result};
use proxenos_mesh_cert::MeshRoot;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::process::Command;

/// The key-holding handler's startup WARN on a boot with no grant set
/// (`mesh_ssh_agent::warn_live_requester_rows`, its "unknown" arm).
const SERVING_UNKNOWN: &str = "serve_ssh_agent is set but NO grant set is installed";

/// Boot a mesh seat whose `[mesh]` table sets `serve_ssh_agent` to `key` (`None`:
/// the key is absent) and return everything it printed up to and including
/// `mesh_started`. The daemon is SIGKILLed after: nothing here needs its
/// shutdown, and a mesh seat's graceful drain costs 30 s.
async fn boot_log(key: Option<bool>) -> Result<String> {
    let (_state_parent, state) = crate::isolated::state_tempdir()?;
    let logs = TempDir::new()?;
    let root_pub = state.path().join("mesh").join("root-pub.sec1");
    std::fs::create_dir_all(root_pub.parent().expect("has a parent"))?;
    std::fs::write(&root_pub, MeshRoot::generate().root_public_sec1())?;
    let serve_ssh_agent = key
        .map(|value| format!("serve_ssh_agent = {value}\n"))
        .unwrap_or_default();
    std::fs::write(
        state.path().join("config.toml"),
        format!(
            "[mesh]\nroot_pub_path = {root_pub:?}\nverifier_policy = \"allow-dev-software\"\n\
             relay_urls = []\nlan_discovery = false\n{serve_ssh_agent}"
        ),
    )?;

    let proxd = env!("CARGO_BIN_EXE_proxd");
    #[cfg(target_os = "macos")]
    ensure_proxd_signed(std::path::Path::new(proxd))?;
    crate::common::link_shared_images(state.path())?;
    let log_path = logs.path().join("proxd.log");
    let log = std::fs::File::create(&log_path)?;
    let child = Command::new(proxd)
        .arg("--state-dir")
        .arg(state.path())
        .arg("--log-level")
        .arg("info")
        .arg("--backend")
        .arg("memory")
        .env("PROXENOS_SKIP_BACKEND_DOCTOR", "1")
        .env("PROXENOS_POOL_PROBE_INTERVAL", "86400")
        .env("NO_COLOR", "1")
        // Socket isolation, as `LiveDaemon` does it.
        .env("TMPDIR", state.path())
        .env("XDG_RUNTIME_DIR", state.path())
        // An upstream is CONFIGURED on both seats — it need not answer: the
        // handler connects per request, and nothing here asks.
        .env(
            "PROXENOS_SSH_AGENT_SOCKET",
            state.path().join("upstream.sock"),
        )
        // A developer's own dialing-seat setting must not give this seat a
        // host door.
        .env_remove("PROXENOS_SSH_AGENT_FORWARD_SEAT")
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log))
        .spawn()
        .context("spawn proxd")?;
    let mut child = ReapOnDrop(child);

    let deadline = Instant::now() + Duration::from_secs(30);
    let printed = loop {
        let printed = std::fs::read_to_string(&log_path).unwrap_or_default();
        if printed.contains("mesh_started") {
            break printed;
        }
        if let Some(status) = child.try_wait()? {
            anyhow::bail!("proxd exited ({status}) before mesh_started:\n{printed}");
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "no mesh_started within 30 s:\n{printed}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let _ = child.kill().await;
    Ok(printed)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_absent_serve_agent_builds_no_key_holding_handler() -> Result<()> {
    let (set, absent) = tokio::try_join!(boot_log(Some(true)), boot_log(None))?;

    // The instrument first: a seat that SETS the key prints the handler's
    // line before the barrier. Without this, silence below would prove nothing.
    let before_barrier = set.split("mesh_started").next().unwrap_or_default();
    assert!(
        before_barrier.contains(SERVING_UNKNOWN),
        "serve_ssh_agent = true printed no key-holding-handler WARN before mesh_started; \
         the instrument cannot see the handler:\n{set}"
    );

    // Every serving-side line the daemon prints starts `serve_ssh_agent is set` or
    // `serve_ssh_agent:`; an absent key must print neither.
    assert!(
        !absent.contains("serve_ssh_agent is set") && !absent.contains("serve_ssh_agent:"),
        "an ABSENT serve_ssh_agent built the key-holding handler:\n{absent}"
    );
    Ok(())
}
