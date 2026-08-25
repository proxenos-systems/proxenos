// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The fleet-SSH doors (IPC tags 102–103, gortyn/2.2) against a REAL
//! `proxd`. The mesh-less case proves the production wiring the kernel
//! rig cannot: `main.rs` sets the pin store on EVERY daemon (tag 103
//! answers EMPTY, never `unavailable`) while the dial seam stays unset
//! without `[mesh]` (tag 102 answers `unavailable`). Runs identically in
//! the `--no-default-features` opt-out lane.

#![cfg(unix)]

use crate::common::{LiveDaemon, open_session, round_trip, serial_guard};
use anyhow::{Result, bail};
use proxenos_proto::ipc as proto;

const SEAT: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";

#[tokio::test]
async fn ssh_doors_on_a_mesh_less_daemon_answer_empty_pins_and_unavailable_dial() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    open_session(&mut d).await?;

    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SshKnownHosts(proto::SshKnownHostsRequest {
            host: format!("{SEAT}.mesh"),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::SshKnownHosts(r) => {
            assert!(r.lines.is_empty(), "an unpinned seat is an EMPTY answer");
        }
        proto::server_frame::Body::Error(e) => bail!(
            "tag 103 must answer on every daemon (the pin store is set at startup); got {}: {}",
            e.code,
            e.message
        ),
        other => bail!("unexpected body: {other:?}"),
    }

    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SshDial(proto::SshDialRequest {
            target_device_uuid: SEAT.into(),
            target_service: String::new(),
            dial_capability_id: "not-consulted".into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::Error(e) => {
            assert_eq!(e.code, "unavailable");
            assert!(e.message.contains("not configured"), "{}", e.message);
        }
        other => bail!("a mesh-less daemon must refuse the dial unavailable; got {other:?}"),
    }

    // Still in RPC mode: the session closes cleanly.
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::Ping(proto::PingRequest {}),
    )
    .await?;
    assert!(matches!(body, proto::server_frame::Body::Ping(_)));
    Ok(())
}

#[cfg(feature = "mesh")]
mod baselines;
#[cfg(feature = "mesh")]
mod rig;

/// gortyn/2.2 C7: two REAL `proxd` (a serving target and a dialing seat)
/// over real loopback iroh, driven by the REAL `proxenos-ssh` client as
/// a subprocess — the dial path, the relay, and the pin lifecycle proven
/// from OUTSIDE the daemon. Enforcement stays `off` on both (no
/// `[grants]`); admission is gated by the target's installed seq-1 grant
/// set regardless, which is the point.
#[cfg(feature = "mesh")]
mod two_proxd {
    use super::rig::*;
    use crate::common::{locate_proxenos_ssh_bin, serial_guard};
    use anyhow::{Context as _, Result, anyhow, ensure};
    use std::path::Path;
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    use tempfile::TempDir;

    #[tokio::test]
    async fn two_proxd_dial_pin_lifecycle_through_real_client() -> Result<()> {
        let _serial = serial_guard().await;
        let Some(client) = locate_proxenos_ssh_bin() else {
            eprintln!("skip: proxenos-ssh is not built beside proxd (narrow -p run)");
            return Ok(());
        };
        let sshd_port = spawn_echo_then_close_sshd().await?;
        let mut pair =
            boot_pair(client, sshd_port, &format!("{HOST_KEY_ONE} root@target\n")).await?;
        let (client, dialer_state, pin_path, host) = (
            pair.client.clone(),
            pair.dialer_state.clone(),
            pair.pin_path.clone(),
            pair.host.clone(),
        );

        // (1) First dial: echo round-trip, clean close, first-connect pin.
        let run = run_client(&client, &dialer_state, &["dial", &host], b"hello\n").await?;
        ensure!(
            run.code == 0,
            "first dial: code {} stderr {:?}",
            run.code,
            run.stderr
        );
        ensure!(run.stdout == "hello\n", "echo: {:?}", run.stdout);
        let pins =
            std::fs::read_to_string(&pin_path).context("the pin file after the first dial")?;
        ensure!(
            pins.lines().any(|l| l == format!("{host} {HOST_KEY_ONE}")),
            "first-connect pin `<uuid>.mesh <type> <b64>`: {pins:?}"
        );

        // (2) Second dial: same pin, byte-identical file.
        let run = run_client(&client, &dialer_state, &["dial", &host], b"hello\n").await?;
        ensure!(run.code == 0, "second dial: {:?}", run.stderr);
        ensure!(
            std::fs::read_to_string(&pin_path)? == pins,
            "a matching pin is not rewritten"
        );

        // (3) Rotate the target's host key (read per accept — no restart):
        // the dial is admitted target-side, then REFUSED dialer-side
        // pre-splice, naming the seat and the pin file.
        std::fs::write(&pair.host_key_pub, format!("{HOST_KEY_TWO} root@target\n"))?;
        let run = run_client(&client, &dialer_state, &["dial", &host], b"hello\n").await?;
        ensure!(
            run.code == 255,
            "mismatch: code {} stdout {:?}",
            run.code,
            run.stdout
        );
        ensure!(
            run.stdout.is_empty(),
            "no bytes cross on a mismatch: {:?}",
            run.stdout
        );
        for needle in ["permission_denied", TARGET, &pin_path.display().to_string()] {
            ensure!(
                run.stderr.contains(needle),
                "mismatch stderr lacks {needle:?}: {:?}",
                run.stderr
            );
        }
        ensure!(
            run.stderr.lines().count() == 1,
            "ONE stderr line: {:?}",
            run.stderr
        );
        ensure!(pin_key(&std::fs::read_to_string(&pin_path)?).as_deref() == Some(HOST_KEY_ONE));

        // (4) The remedy: remove the pin → the next dial re-pins the NEW key.
        std::fs::remove_file(&pin_path)?;
        let run = run_client(&client, &dialer_state, &["dial", &host], b"hello\n").await?;
        ensure!(run.code == 0, "re-pin dial: {:?}", run.stderr);
        ensure!(run.stdout == "hello\n");
        ensure!(pin_key(&std::fs::read_to_string(&pin_path)?).as_deref() == Some(HOST_KEY_TWO));

        // (5) known-hosts: the invocation-local wildcard works for both
        // accepted input forms. The hook takes `%h` (always the resolved
        // `<uuid>.mesh`) because `%H` is the lookup key — a HostKeyAlias or
        // `[host]:port` — the client cannot map to a uuid, so strict checking
        // failed; `*` is safe because OpenSSH feeds this stdout only into the
        // in-memory key list for the host being verified (and exec's the
        // hook directly — no shell is involved).
        let run = run_client(&client, &dialer_state, &["known-hosts", &host], b"").await?;
        ensure!(run.code == 0, "{:?}", run.stderr);
        ensure!(
            run.stdout == format!("* {HOST_KEY_TWO}\n"),
            "{:?}",
            run.stdout
        );
        let bracketed = format!("[{host}]:2222");
        let run = run_client(&client, &dialer_state, &["known-hosts", &bracketed], b"").await?;
        ensure!(run.code == 0, "{:?}", run.stderr);
        ensure!(
            run.stdout == format!("* {HOST_KEY_TWO}\n"),
            "{:?}",
            run.stdout
        );

        // (6) An unknown seat refuses not_found; a dead state dir is 255.
        let run = run_client(
            &client,
            &dialer_state,
            &["dial", &format!("{UNKNOWN}.mesh")],
            b"",
        )
        .await?;
        ensure!(
            run.code == 255 && run.stderr.contains("not_found"),
            "{:?}",
            run.stderr
        );
        let empty = TempDir::new()?;
        let run = run_client(&client, empty.path(), &["dial", &host], b"").await?;
        ensure!(
            run.code == 255 && run.stderr.starts_with("proxenos-ssh: "),
            "{:?}",
            run.stderr
        );

        // (7) The audit trails on BOTH ends.
        let (dialed, issued, served) = closed_rows(&mut pair).await?;
        ensure!(dialed.iter().all(|p| p.direction == "dialed"), "{dialed:?}");
        ensure!(
            dialed.len() >= 3,
            "three successful dials + the mismatch: {dialed:?}"
        );
        let clean: Vec<_> = dialed
            .iter()
            .filter(|p| p.bytes_up == 6 && p.bytes_down == 6)
            .collect();
        ensure!(
            clean.len() == 3,
            "hello\\n both ways on the three OK dials: {dialed:?}"
        );
        ensure!(clean.iter().all(|p| p.peer_device_uuid == TARGET));
        ensure!(
            issued.len() == 5,
            "one SshDial mint per client dial that reached the daemon (4 to the target + the unknown seat): {issued:?}"
        );
        ensure!(
            issued
                .iter()
                .all(|p| p.label == "proxenos-ssh dial" && p.binding == "session")
        );
        ensure!(
            served
                .iter()
                .all(|p| p.direction == "served" && p.peer_device_uuid == DIALER),
            "{served:?}"
        );
        ensure!(served.len() >= 3, "{served:?}");
        ensure!(
            served
                .iter()
                .filter(|p| p.bytes_up == 6 && p.bytes_down == 6)
                .count()
                == 3,
            "{served:?}"
        );
        Ok(())
    }

    /// The live proof: what C7's echo stand-in cannot show — OpenSSH accepts
    /// the include the REAL `proxenos-ssh enable` writes (global Include
    /// before a later alias, the dialer's `--state-dir` spliced into both
    /// hook lines), wildcard `KnownHostsCommand` output satisfies
    /// `StrictHostKeyChecking yes` for a `HostKeyAlias` and a non-default
    /// port, and the splice is transparent under KEX, a 1 MiB `cat >`, and
    /// scp flow control. A transcript is written when
    /// `PROXENOS_LIVE_SSH_TRANSCRIPT_DIR` is set (the spike's evidence-dir
    /// idiom).
    #[tokio::test]
    async fn live_ssh_and_scp_through_the_real_proxy_command() -> Result<()> {
        let _serial = serial_guard().await;
        if let Some(reason) = live_ssh_skip_reason() {
            eprintln!("skip: {reason}");
            return Ok(());
        }
        let Some(client) = locate_proxenos_ssh_bin() else {
            eprintln!("skip: proxenos-ssh is not built beside proxd (narrow -p run)");
            return Ok(());
        };
        let sshd = sshd_path().expect("checked by the skip reason");
        let user = std::env::var("USER").context("USER is unset")?;

        // ---- A real, unprivileged sshd on loopback ----
        let live = TempDir::new()?;
        let host_key = live.path().join("hostkey");
        let client_key = live.path().join("clientkey");
        keygen(&host_key)?;
        keygen(&client_key)?;
        std::fs::copy(
            live.path().join("clientkey.pub"),
            live.path().join("authorized_keys"),
        )?;
        let sshd_port = free_port()?;
        let mut sshd_config = format!(
            "Port {sshd_port}\nListenAddress 127.0.0.1\nHostKey {}\nAuthorizedKeysFile {}\n\
             PidFile none\nStrictModes no\nUsePAM no\nPasswordAuthentication no\n\
             KbdInteractiveAuthentication no\n",
            host_key.display(),
            live.path().join("authorized_keys").display()
        );
        let sftp_server = sftp_server_path();
        if let Some(sftp) = &sftp_server {
            sshd_config.push_str(&format!("Subsystem sftp {}\n", sftp.display()));
        }
        let sshd_config_path = live.path().join("sshd_config");
        std::fs::write(&sshd_config_path, &sshd_config)?;
        let sshd_log = std::fs::File::create(live.path().join("sshd.log"))?;
        let _sshd = tokio::process::Command::new(&sshd)
            .args(["-D", "-e", "-f"])
            .arg(&sshd_config_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(sshd_log)
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("spawn {}", sshd.display()))?;
        let deadline = Instant::now() + PATIENCE;
        while tokio::net::TcpStream::connect(("127.0.0.1", sshd_port))
            .await
            .is_err()
        {
            ensure!(
                Instant::now() < deadline,
                "sshd did not listen on {sshd_port} within {PATIENCE:?}"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let host_key_pub_contents = std::fs::read_to_string(live.path().join("hostkey.pub"))?;

        // ---- The pair, splicing to that sshd and serving its real .pub ----
        let mut pair = boot_pair(client, sshd_port, &host_key_pub_contents).await?;

        // ---- The include the REAL `enable` writes, never a hand copy ----
        // A hand-copied block drifted three times in one PR. HOME is a
        // directory under the test's temp dir (never the real one), so
        // `enable` lands `<home>/.ssh/config.d/proxenos`; the ONE rewrite is
        // the dialer's `--state-dir`, inserted after the quoted executable on
        // both hook lines, and that result is what `-F` includes.
        let home = live.path().join("home");
        std::fs::create_dir_all(&home)?;
        let enable = tokio::time::timeout(
            PATIENCE,
            tokio::process::Command::new(&pair.client)
                .arg("enable")
                .env("HOME", &home)
                .stdin(Stdio::null())
                .output(),
        )
        .await
        .map_err(|_| anyhow!("proxenos-ssh enable did not exit within {PATIENCE:?}"))??;
        ensure!(
            enable.status.success(),
            "proxenos-ssh enable: {}",
            String::from_utf8_lossy(&enable.stderr)
        );
        let generated = std::fs::read_to_string(home.join(".ssh/config.d/proxenos"))?;
        // `enable` names the canonical executable; the rewrite must too.
        let exe = pair.client.canonicalize()?;
        let mut rewritten = generated.clone();
        for hook in ["dial", "known-hosts"] {
            let from = format!("\"{}\" {hook} ", exe.display());
            let to = format!(
                "\"{}\" --state-dir \"{}\" {hook} ",
                exe.display(),
                pair.dialer_state.display()
            );
            ensure!(
                generated.matches(&from).count() == 2,
                "both blocks carry the {hook} hook: {generated}"
            );
            rewritten = rewritten.replace(&from, &to);
        }
        ensure!(
            rewritten.lines().any(|l| l.starts_with("Match host \""))
                && rewritten
                    .lines()
                    .any(|l| l.starts_with("Match final host \"")),
            "the rewritten include keeps both Match blocks: {rewritten}"
        );
        let include = live.path().join("proxenos-include");
        std::fs::write(&include, &rewritten)?;
        // The test's own lines — identity, the throwaway known_hosts files,
        // batch mode — live in the alias stanza; the include supplies the
        // hooks and the host-key policy.
        let config = live.path().join("ssh_config");
        std::fs::write(
            &config,
            format!(
                "Include \"{}\"\n\
                 Host target\n    HostName {host}\n    HostKeyAlias proxenos-e2e-alias\n\
                 \x20   StrictHostKeyChecking yes\n    UserKnownHostsFile /dev/null\n\
                 \x20   GlobalKnownHostsFile /dev/null\n    IdentitiesOnly yes\n\
                 \x20   IdentityFile {key}\n    User {user}\n    BatchMode yes\n",
                include.display(),
                host = pair.host,
                key = client_key.display(),
            ),
        )?;

        let mut runs: Vec<SshRun> = Vec::new();
        // ssh target true — the first connect pins the real host key.
        let run = run_openssh("ssh", &config, &["target", "true"], b"").await?;
        ensure!(run.code == 0, "ssh target true: {}", run.stderr);
        let pins = std::fs::read_to_string(&pair.pin_path)?;
        let expected_pin = host_key_pub_contents
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" ");
        ensure!(
            pins.lines()
                .any(|l| l == format!("{} {expected_pin}", pair.host)),
            "the REAL host key is pinned: {pins:?}"
        );
        runs.push(run);

        // 1 MiB up through `cat >`, byte-equal.
        let mut payload = vec![0u8; 1 << 20];
        for (i, b) in payload.iter_mut().enumerate() {
            *b = (i as u32).wrapping_mul(2_654_435_761).to_le_bytes()[i % 4] ^ (i as u8);
        }
        let out = live.path().join("out");
        let run = run_openssh(
            "ssh",
            &config,
            &["target", &format!("cat > {}", out.display())],
            &payload,
        )
        .await?;
        ensure!(run.code == 0, "ssh cat >: {}", run.stderr);
        ensure!(std::fs::read(&out)? == payload, "1 MiB round trip up");
        runs.push(run);

        // scp the same file, byte-equal (SFTP mode when the subsystem
        // exists, legacy `-O` otherwise).
        let input = live.path().join("in");
        std::fs::write(&input, &payload)?;
        let out2 = live.path().join("out2");
        let scp_target = format!("target:{}", out2.display());
        let mut scp_args = vec![input.to_str().unwrap(), scp_target.as_str()];
        if sftp_server.is_none() {
            scp_args.insert(0, "-O");
        }
        let run = run_openssh("scp", &config, &scp_args, b"").await?;
        ensure!(run.code == 0, "scp: {}", run.stderr);
        ensure!(std::fs::read(&out2)? == payload, "1 MiB scp round trip");
        runs.push(run);

        // The wildcard KnownHostsCommand row also covers a non-default port.
        let run = run_openssh("ssh", &config, &["-p", "2222", "target", "true"], b"").await?;
        ensure!(run.code == 0, "ssh -p 2222: {}", run.stderr);
        runs.push(run);

        // The -vvv transcript.
        let run = run_openssh("ssh", &config, &["-vvv", "target", "true"], b"").await?;
        ensure!(run.code == 0, "ssh -vvv: {}", run.stderr);
        ensure!(
            run.stderr.contains("Executing proxy command") || run.stderr.contains("proxy command"),
            "the -vvv transcript shows the ProxyCommand: {}",
            run.stderr
        );
        let transcript = run.stderr.clone();
        runs.push(run);

        // ---- Both audit trails ----
        let (dialed, issued, served) = closed_rows(&mut pair).await?;
        ensure!(dialed.len() >= 5, "five ssh sessions dialed: {dialed:?}");
        ensure!(
            dialed.iter().all(|p| p.direction == "dialed"
                && p.peer_device_uuid == TARGET
                && p.bytes_up > 0
                && p.bytes_down > 0),
            "{dialed:?}"
        );
        ensure!(issued.len() >= 5, "{issued:?}");
        ensure!(served.len() >= 5, "five ssh sessions served: {served:?}");
        ensure!(
            served.iter().all(|p| p.direction == "served"
                && p.peer_device_uuid == DIALER
                && p.bytes_up > 0
                && p.bytes_down > 0),
            "{served:?}"
        );
        let one_mib_rows = served.iter().filter(|p| p.bytes_up > (1 << 20)).count();
        ensure!(
            one_mib_rows >= 2,
            "the cat> and scp sessions carried ≥ 1 MiB up: {served:?}"
        );

        // ---- Evidence (opt-in) ----
        if let Some(dir) = std::env::var_os("PROXENOS_LIVE_SSH_TRANSCRIPT_DIR") {
            let hostname = std::process::Command::new("hostname")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_else(|_| "unknown".into());
            let ssh_v = std::process::Command::new("ssh")
                .arg("-V")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stderr).trim().to_string())
                .unwrap_or_default();
            let mut text = format!(
                "# gortyn/2.2 C8 — live ssh/scp through the real ProxyCommand\n\
                 host: {hostname}\nssh: {ssh_v}\nsshd: {}\nsftp-server: {}\n\
                 stand-in sshd port: {sshd_port}\ntarget: {TARGET}\ndialer: {DIALER}\n\n",
                sshd.display(),
                sftp_server
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "none (scp -O)".into()),
            );
            for r in &runs {
                text.push_str(&format!(
                    "$ {} -F <cfg> {}\nexit={} stdout={} B stderr={} B\n\n",
                    if r.args.iter().any(|a| a.starts_with("target:")) {
                        "scp"
                    } else {
                        "ssh"
                    },
                    r.args.join(" "),
                    r.code,
                    r.stdout.len(),
                    r.stderr.len()
                ));
            }
            text.push_str("## audit: dialer ssh.stream_closed\n");
            for p in &dialed {
                text.push_str(&format!("{p:?}\n"));
            }
            text.push_str("## audit: target ssh.stream_closed\n");
            for p in &served {
                text.push_str(&format!("{p:?}\n"));
            }
            text.push_str("\n## ssh -vvv target true (stderr)\n");
            text.push_str(&transcript);
            text.push_str("\n## sshd -e log\n");
            text.push_str(
                &std::fs::read_to_string(live.path().join("sshd.log")).unwrap_or_default(),
            );
            let path = Path::new(&dir).join(format!("M2.2-live-ssh-{hostname}.txt"));
            std::fs::write(&path, text).with_context(|| format!("write {}", path.display()))?;
            eprintln!("transcript: {}", path.display());
        }
        Ok(())
    }
}
