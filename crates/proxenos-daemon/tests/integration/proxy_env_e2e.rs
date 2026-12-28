// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What a real `proxd` says at its start about a proxy in its environment.

use anyhow::Result;

use crate::http_key_e2e::Rig;

/// Every variable that can name a proxy for the HTTP library.
const PROXY_VARS: [&str; 6] = [
    "HTTP_PROXY",
    "http_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
];

const DIRECT: &str = "local model servers are always reached directly";

fn without_proxy(proxd: &mut std::process::Command) {
    for var in PROXY_VARS {
        proxd.env_remove(var);
    }
}

/// The line names the variable and never its value, which may hold a password.
#[tokio::test]
async fn a_proxy_in_the_environment_is_named_without_its_value() -> Result<()> {
    let rig = Rig::new()?;
    let daemon = rig
        .start(|proxd| {
            without_proxy(proxd);
            proxd.env(
                "HTTPS_PROXY",
                "http://someone:a-password@proxy.invalid:3128",
            );
        })
        .await?;
    let log = daemon.text();
    let lines: Vec<_> = log.lines().filter(|line| line.contains(DIRECT)).collect();
    assert_eq!(lines.len(), 1, "{log}");
    assert!(lines[0].contains("HTTPS_PROXY is set"), "{}", lines[0]);
    for part in ["someone", "a-password", "proxy.invalid"] {
        assert!(!log.contains(part), "the log has the value: {log}");
    }
    drop(daemon);

    let daemon = rig.start(without_proxy).await?;
    assert!(!daemon.text().contains(DIRECT), "{}", daemon.text());
    Ok(())
}
